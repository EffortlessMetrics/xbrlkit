use super::validate_fact_dimensions;
use super::{
    DimensionalValidationResult, is_descendant_member, summarize_results,
    validate_context_dimensions,
};
use anyhow::Context as _;
use xbrlkit_contexts::{
    Context, DimensionMember, DimensionalContainer, EntityIdentifier, Period, parse_contexts,
};
use xbrlkit_report_types::{ExpandedName, Fact, ValidationFinding};
use xbrlkit_taxonomy_types::{Dimension, DimensionTaxonomy, Domain, DomainMember, Hypercube};

const US_GAAP_NS: &str = "http://fasb.org/us-gaap/2024";
const DIM_NS: &str = "http://example.com/dim";
const CUSTOM_NS: &str = "http://example.com/custom";

fn expanded(namespace: &str, local: &str) -> String {
    ExpandedName::new(namespace, local).key()
}

fn us_gaap(local: &str) -> String {
    expanded(US_GAAP_NS, local)
}

fn dim(local: &str) -> String {
    expanded(DIM_NS, local)
}

fn custom(local: &str) -> String {
    expanded(CUSTOM_NS, local)
}

fn create_test_taxonomy() -> DimensionTaxonomy {
    let mut taxonomy = DimensionTaxonomy::new();

    // Add explicit dimension
    taxonomy.add_dimension(Dimension::Explicit {
        qname: us_gaap("StatementScenarioAxis"),
        default_domain: Some(us_gaap("StatementScenarioDomain")),
        required: true,
    });

    // Add domain with members
    let mut domain = Domain::new(us_gaap("StatementScenarioDomain"));
    domain.add_member(DomainMember {
        qname: us_gaap("ScenarioActualMember"),
        parent: None,
        order: 1,
        label: Some("Actual".to_string()),
    });
    domain.add_member(DomainMember {
        qname: us_gaap("ScenarioBudgetMember"),
        parent: None,
        order: 2,
        label: Some("Budget".to_string()),
    });
    taxonomy.add_domain(domain);

    // Link dimension to domain
    taxonomy.link_dimension_domain(
        us_gaap("StatementScenarioAxis"),
        us_gaap("StatementScenarioDomain"),
    );

    // Add hypercube
    let mut hypercube = Hypercube::new(us_gaap("StatementTable"));
    hypercube.add_dimension(us_gaap("StatementScenarioAxis"), true);
    taxonomy.add_hypercube(hypercube);

    // Associate concept with hypercube
    taxonomy.associate_concept_hypercube(us_gaap("Revenue"), us_gaap("StatementTable"), true);

    taxonomy
}

fn create_test_context_with_dims(id: &str, dims: Vec<(String, String)>) -> Context {
    Context {
        id: id.to_string(),
        entity: EntityIdentifier {
            scheme: "http://www.sec.gov/CIK".to_string(),
            value: "0000320193".to_string(),
        },
        entity_segment: None,
        period: Period::Instant("2024-12-31".to_string()),
        scenario: Some(DimensionalContainer {
            dimensions: dims
                .into_iter()
                .map(|(d, m)| DimensionMember {
                    dimension: d,
                    member: m,
                    is_typed: false,
                    typed_value: None,
                })
                .collect(),
            raw_xml: None,
        }),
    }
}

#[test]
fn test_validate_context_with_valid_dimensions() {
    let taxonomy = create_test_taxonomy();
    let context = create_test_context_with_dims(
        "ctx-1",
        vec![(
            us_gaap("StatementScenarioAxis"),
            us_gaap("ScenarioActualMember"),
        )],
    );

    let result = validate_context_dimensions(&context, &us_gaap("Revenue"), &taxonomy);

    assert!(
        result.findings.is_empty(),
        "Expected no findings for valid dimensions"
    );
    assert_eq!(result.present_dimensions.len(), 1);
    assert!(
        result.missing_dimensions.is_empty(),
        "expected empty: {:?}",
        result.missing_dimensions
    );
}

#[test]
fn test_validate_context_with_missing_required_dimension() {
    let taxonomy = create_test_taxonomy();
    let context = create_test_context_with_dims("ctx-1", vec![]);

    let result = validate_context_dimensions(&context, &us_gaap("Revenue"), &taxonomy);

    assert!(
        !result.findings.is_empty(),
        "Expected findings for missing dimension"
    );
    assert_eq!(result.missing_dimensions.len(), 1);
    assert_eq!(
        result.missing_dimensions[0],
        us_gaap("StatementScenarioAxis")
    );
}

#[test]
fn test_validate_context_with_invalid_member() {
    let taxonomy = create_test_taxonomy();
    let context = create_test_context_with_dims(
        "ctx-1",
        vec![(us_gaap("StatementScenarioAxis"), us_gaap("InvalidMember"))],
    );

    let result = validate_context_dimensions(&context, &us_gaap("Revenue"), &taxonomy);

    assert!(
        !result.findings.is_empty(),
        "Expected findings for invalid member"
    );
    let has_invalid_member = result
        .findings
        .iter()
        .any(|f| f.rule_id == "XBRL.DIMENSION.INVALID_MEMBER");
    assert!(has_invalid_member, "Expected INVALID_MEMBER finding");
}

#[test]
fn members_of_every_linked_domain_are_valid() -> anyhow::Result<()> {
    let mut taxonomy = create_test_taxonomy();
    let mut domain = Domain::new(us_gaap("OtherDomain"));
    domain.add_member(DomainMember {
        qname: us_gaap("OtherMember"),
        ..DomainMember::default()
    });
    taxonomy.add_domain(domain);
    taxonomy.link_dimension_domain(us_gaap("StatementScenarioAxis"), us_gaap("OtherDomain"));

    let findings_for = |member: &str| {
        let context = create_test_context_with_dims(
            "ctx-1",
            vec![(us_gaap("StatementScenarioAxis"), us_gaap(member))],
        );
        validate_context_dimensions(&context, &us_gaap("Revenue"), &taxonomy).findings
    };
    anyhow::ensure!(findings_for("ScenarioActualMember") == []);
    anyhow::ensure!(findings_for("OtherMember") == []);
    let findings = findings_for("InvalidMember");
    anyhow::ensure!(findings.len() == 1, "{findings:?}");
    anyhow::ensure!(
        findings.first().context("finding")?.rule_id == "XBRL.DIMENSION.INVALID_MEMBER"
    );
    for domain in ["StatementScenarioDomain", "OtherDomain"] {
        anyhow::ensure!(
            findings
                .first()
                .context("finding")?
                .message
                .contains(&us_gaap(domain)),
            "{findings:?}"
        );
    }

    Ok(())
}

#[test]
fn a_default_member_must_be_omitted_from_contexts() -> anyhow::Result<()> {
    let mut taxonomy = create_test_taxonomy();
    taxonomy.dimension_defaults.insert(
        us_gaap("StatementScenarioAxis"),
        us_gaap("ScenarioActualMember"),
    );
    let findings_for = |dimensions| {
        let context = create_test_context_with_dims("ctx-1", dimensions);
        validate_context_dimensions(&context, &us_gaap("Revenue"), &taxonomy).findings
    };
    let axis = us_gaap("StatementScenarioAxis");

    anyhow::ensure!(findings_for(vec![]) == []);
    anyhow::ensure!(findings_for(vec![(axis.clone(), us_gaap("ScenarioBudgetMember"))]) == []);
    let findings = findings_for(vec![(axis, us_gaap("ScenarioActualMember"))]);
    anyhow::ensure!(findings.len() == 1, "{findings:?}");
    anyhow::ensure!(
        findings.first().context("finding")?.rule_id == "XBRL.DIMENSION.DEFAULT_MEMBER_REPORTED"
    );
    anyhow::ensure!(findings.first().context("finding")?.severity == "error");

    Ok(())
}

#[test]
fn test_summarize_results() {
    let results = vec![
        DimensionalValidationResult {
            context_id: "ctx-1".to_string(),
            findings: vec![ValidationFinding {
                rule_id: "TEST".to_string(),
                severity: "error".to_string(),
                message: "Test error".to_string(),
                member: None,
                subject: None,
            }],
            present_dimensions: vec![],
            missing_dimensions: vec!["dim1".to_string()],
        },
        DimensionalValidationResult {
            context_id: "ctx-2".to_string(),
            findings: vec![],
            present_dimensions: vec!["dim2".to_string()],
            missing_dimensions: vec![],
        },
    ];

    let summary = summarize_results(&results);

    assert_eq!(summary.total_contexts, 2);
    assert_eq!(summary.contexts_with_errors, 1);
    assert_eq!(summary.contexts_with_missing_dims, 1);
    assert_eq!(summary.total_findings, 1);
    assert!(summary.unique_missing_dimensions.contains("dim1"));
}

fn create_test_typed_taxonomy(value_type: &str) -> DimensionTaxonomy {
    let mut taxonomy = DimensionTaxonomy::new();

    taxonomy.add_dimension(Dimension::Typed {
        qname: dim("TypedAxis"),
        value_type: value_type.to_string(),
        required: true,
    });

    taxonomy
}

fn create_test_context_with_typed_dim(id: &str, value: &str) -> Context {
    Context {
        id: id.to_string(),
        entity: EntityIdentifier {
            scheme: "http://www.sec.gov/CIK".to_string(),
            value: "0000320193".to_string(),
        },
        entity_segment: None,
        period: Period::Instant("2024-12-31".to_string()),
        scenario: Some(DimensionalContainer {
            dimensions: vec![DimensionMember {
                dimension: dim("TypedAxis"),
                member: value.to_string(),
                is_typed: true,
                typed_value: Some(value.to_string()),
            }],
            raw_xml: None,
        }),
    }
}

#[test]
fn test_validate_typed_string_value() {
    let taxonomy = create_test_typed_taxonomy("xs:string");
    let context = create_test_context_with_typed_dim("ctx-1", "Any string value");

    let result = validate_context_dimensions(&context, &us_gaap("Revenue"), &taxonomy);

    assert!(
        result.findings.is_empty(),
        "Expected no findings for valid string value"
    );
}

#[test]
fn test_validate_typed_decimal_value_valid() {
    let taxonomy = create_test_typed_taxonomy("xs:decimal");
    let context = create_test_context_with_typed_dim("ctx-1", "123.45");

    let result = validate_context_dimensions(&context, &us_gaap("Revenue"), &taxonomy);

    assert!(
        result.findings.is_empty(),
        "Expected no findings for valid decimal value"
    );
}

#[test]
fn test_validate_typed_decimal_value_invalid() {
    let taxonomy = create_test_typed_taxonomy("xs:decimal");
    let context = create_test_context_with_typed_dim("ctx-1", "not-a-number");

    let result = validate_context_dimensions(&context, &us_gaap("Revenue"), &taxonomy);

    assert!(
        !result.findings.is_empty(),
        "Expected findings for invalid decimal value"
    );
    let has_invalid_value = result
        .findings
        .iter()
        .any(|f| f.rule_id == "XBRL.DIMENSION.INVALID_TYPED_VALUE");
    assert!(has_invalid_value, "Expected INVALID_TYPED_VALUE finding");
}

#[test]
fn test_validate_typed_integer_value_valid() {
    let taxonomy = create_test_typed_taxonomy("xs:integer");
    let context = create_test_context_with_typed_dim("ctx-1", "-42");

    let result = validate_context_dimensions(&context, &us_gaap("Revenue"), &taxonomy);

    assert!(
        result.findings.is_empty(),
        "Expected no findings for valid integer value"
    );
}

#[test]
fn test_validate_typed_integer_value_invalid() {
    let taxonomy = create_test_typed_taxonomy("xs:integer");
    let context = create_test_context_with_typed_dim("ctx-1", "3.14");

    let result = validate_context_dimensions(&context, &us_gaap("Revenue"), &taxonomy);

    assert!(
        !result.findings.is_empty(),
        "Expected findings for invalid integer value"
    );
    assert!(
        result
            .findings
            .iter()
            .any(|f| f.rule_id == "XBRL.DIMENSION.INVALID_TYPED_VALUE")
    );
}

#[test]
fn test_validate_typed_date_value_valid() {
    let taxonomy = create_test_typed_taxonomy("xs:date");
    let context = create_test_context_with_typed_dim("ctx-1", "2024-03-15");

    let result = validate_context_dimensions(&context, &us_gaap("Revenue"), &taxonomy);

    assert!(
        result.findings.is_empty(),
        "Expected no findings for valid date value"
    );
}

#[test]
fn test_validate_typed_date_value_invalid() {
    let taxonomy = create_test_typed_taxonomy("xs:date");
    let context = create_test_context_with_typed_dim("ctx-1", "15-03-2024");

    let result = validate_context_dimensions(&context, &us_gaap("Revenue"), &taxonomy);

    assert!(
        !result.findings.is_empty(),
        "Expected findings for invalid date value"
    );
    assert!(
        result
            .findings
            .iter()
            .any(|f| f.rule_id == "XBRL.DIMENSION.INVALID_TYPED_VALUE")
    );
}

#[test]
fn test_validate_typed_boolean_value_valid() {
    let taxonomy = create_test_typed_taxonomy("xs:boolean");

    for value in ["true", "false", "1", "0", "TRUE", "False"] {
        let context = create_test_context_with_typed_dim("ctx-1", value);
        let result = validate_context_dimensions(&context, &us_gaap("Revenue"), &taxonomy);
        assert!(
            result.findings.is_empty(),
            "Expected no findings for valid boolean value '{value}'"
        );
    }
}

#[test]
fn test_validate_typed_boolean_value_invalid() {
    let taxonomy = create_test_typed_taxonomy("xs:boolean");
    let context = create_test_context_with_typed_dim("ctx-1", "yes");

    let result = validate_context_dimensions(&context, &us_gaap("Revenue"), &taxonomy);

    assert!(
        !result.findings.is_empty(),
        "Expected findings for invalid boolean value"
    );
    assert!(
        result
            .findings
            .iter()
            .any(|f| f.rule_id == "XBRL.DIMENSION.INVALID_TYPED_VALUE")
    );
}

#[test]
fn test_validate_typed_empty_value() {
    let taxonomy = create_test_typed_taxonomy("xs:string");
    let context = create_test_context_with_typed_dim("ctx-1", "   ");

    let result = validate_context_dimensions(&context, &us_gaap("Revenue"), &taxonomy);

    assert!(
        !result.findings.is_empty(),
        "Expected findings for empty typed value"
    );
    assert!(
        result
            .findings
            .iter()
            .any(|f| f.rule_id == "XBRL.DIMENSION.EMPTY_TYPED_VALUE")
    );
}

#[test]
fn unsupported_typed_value_types_are_disclosed() -> anyhow::Result<()> {
    let taxonomy = create_test_typed_taxonomy("{http://example.com/custom}CustomType");
    let context = create_test_context_with_typed_dim("ctx-1", "any value");

    let findings = validate_context_dimensions(&context, &us_gaap("Revenue"), &taxonomy).findings;

    anyhow::ensure!(findings.len() == 1, "{findings:?}");
    anyhow::ensure!(
        findings.first().context("finding")?.rule_id == "XBRL.DIMENSION.TYPED_VALUE_NOT_CHECKED"
    );
    anyhow::ensure!(findings.first().context("finding")?.severity == "info");
    anyhow::ensure!(findings.first().context("finding")?.member == Some(dim("TypedAxis")));

    Ok(())
}

#[test]
fn typed_values_follow_the_lexical_rules_of_their_type() -> anyhow::Result<()> {
    for (value_type, valid, invalid) in [
        (
            "xs:decimal",
            ["5.", ".5", "-1.25", "+3", "1000000000000000000000000000.1"].as_slice(),
            ["1e3", "1.2.3", "--1", "1-2", ".", "-", "INF"].as_slice(),
        ),
        (
            "xs:integer",
            &["-42", "+7", "123456789012345678901234567890123456789012345"],
            &[
                "1.0",
                "+",
                "--1",
                "1 2",
                "123456789012345678901234567890123456789012345X",
                "-123456789012345678901234567890123456789012345.",
            ],
        ),
        ("xs:positiveInteger", &["1", "007"], &["0", "-1", "1.5"]),
        ("xs:nonNegativeInteger", &["0", "-0"], &["-1"]),
        (
            "xs:unsignedByte",
            &["255"],
            &["256", "99999999999999999999999999999999999999999"],
        ),
        (
            "xs:date",
            &[
                "2024-02-29",
                "2024-03-15Z",
                "2024-03-15-05:00",
                "12024-02-29",
                "10000-02-29",
            ],
            &[
                "2023-02-29",
                "0000-01-01",
                "-0000-01-01",
                "2024-3-15",
                "2024-03-15+15:00",
                "2024-03-15T00:00:00",
                "é-05:00",
            ],
        ),
        (
            "xs:dateTime",
            &[
                "2024-03-15T10:30:00",
                "2024-03-15T10:30:00.5Z",
                "2024-03-15T24:00:00-05:00",
                "-10000-02-29T00:00:00Z",
            ],
            &[
                "2024-03-15",
                "2024-03-15T",
                "0000-01-01T00:00:00",
                "-0000-01-01T00:00:00Z",
                "2024-03-15Tnoon",
                "2024-03-15T25:00:00",
                "2024-03-15T24:00:01",
            ],
        ),
        ("xs:token", &["anything"], &[]),
    ] {
        let taxonomy = create_test_typed_taxonomy(value_type);
        let rules = |value| {
            let context = create_test_context_with_typed_dim("ctx-1", value);
            validate_context_dimensions(&context, &us_gaap("Revenue"), &taxonomy)
                .findings
                .into_iter()
                .map(|finding| finding.rule_id)
                .collect::<Vec<_>>()
        };
        for value in valid {
            anyhow::ensure!(rules(value).is_empty(), "{value_type} accepts {value}");
        }
        for value in invalid {
            anyhow::ensure!(
                rules(value) == ["XBRL.DIMENSION.INVALID_TYPED_VALUE"],
                "{value_type} rejects {value}"
            );
        }
    }

    Ok(())
}

#[test]
fn test_validate_typed_datetime_value_valid() {
    let taxonomy = create_test_typed_taxonomy("xs:dateTime");
    let context = create_test_context_with_typed_dim("ctx-1", "2024-03-15T10:30:00");

    let result = validate_context_dimensions(&context, &us_gaap("Revenue"), &taxonomy);

    assert!(
        result.findings.is_empty(),
        "Expected no findings for valid datetime value"
    );
}

#[test]
fn test_is_descendant_member_follows_parent_links() {
    let actual = us_gaap("ScenarioActualMember");
    let child = us_gaap("ScenarioChildMember");
    let mut domain = Domain::new(us_gaap("ScenarioDomain"));
    domain.add_member(DomainMember {
        qname: actual.clone(),
        parent: None,
        order: 1,
        label: None,
    });
    domain.add_member(DomainMember {
        qname: child.clone(),
        parent: Some(actual.clone()),
        order: 2,
        label: None,
    });

    assert!(is_descendant_member(&domain, &actual, &child));
    assert!(!is_descendant_member(&domain, &child, &actual));
    assert!(!is_descendant_member(
        &domain,
        &actual,
        &us_gaap("MissingMember")
    ));
}

#[test]
fn uri_values_are_explicitly_unverified() -> anyhow::Result<()> {
    let taxonomy = create_test_typed_taxonomy("xs:anyURI");
    for uri in [
        "https://example.com",
        "/local/path",
        "report.htm",
        "urn:isbn:1",
        "mailto:a",
        "#a#b",
    ] {
        let context = create_test_context_with_typed_dim("ctx-1", uri);
        let result = validate_context_dimensions(&context, &us_gaap("Revenue"), &taxonomy);
        let [finding] = result.findings.as_slice() else {
            anyhow::bail!(
                "expected one disclosure for {uri}, got {:?}",
                result.findings
            );
        };
        anyhow::ensure!(
            finding.rule_id == "XBRL.DIMENSION.TYPED_VALUE_NOT_CHECKED"
                && finding.severity == "info",
            "{uri}: {finding:?}"
        );
    }
    Ok(())
}

#[test]
fn test_validate_context_with_unknown_dimension_reports_finding() {
    let taxonomy = create_test_taxonomy();
    let context = create_test_context_with_dims(
        "ctx-1",
        vec![(custom("UnknownAxis"), custom("UnknownMember"))],
    );

    let result = validate_context_dimensions(&context, &us_gaap("Revenue"), &taxonomy);

    assert!(
        !result.findings.is_empty(),
        "Expected findings for unknown dimension"
    );
    assert!(
        result
            .findings
            .iter()
            .any(|f| f.rule_id == "XBRL.DIMENSION.UNKNOWN")
    );
}

#[test]
fn test_validate_typed_date_rejects_impossible_calendar_day() {
    let taxonomy = create_test_typed_taxonomy("xs:date");

    for value in ["2024-02-31", "2023-02-29", "2024-00-10", "2024-13-01"] {
        let context = create_test_context_with_typed_dim("ctx-1", value);
        let result = validate_context_dimensions(&context, &us_gaap("Revenue"), &taxonomy);
        assert!(
            result
                .findings
                .iter()
                .any(|f| f.rule_id == "XBRL.DIMENSION.INVALID_TYPED_VALUE"),
            "Expected INVALID_TYPED_VALUE for impossible date '{value}'"
        );
    }
}

#[test]
fn test_validate_typed_date_accepts_leap_day() {
    let taxonomy = create_test_typed_taxonomy("xs:date");
    let context = create_test_context_with_typed_dim("ctx-1", "2024-02-29");

    let result = validate_context_dimensions(&context, &us_gaap("Revenue"), &taxonomy);

    assert!(
        result.findings.is_empty(),
        "Expected no findings for leap day 2024-02-29"
    );
}

#[test]
fn test_validate_typed_datetime_rejects_impossible_calendar_day() {
    let taxonomy = create_test_typed_taxonomy("xs:dateTime");
    let context = create_test_context_with_typed_dim("ctx-1", "2024-02-31T10:30:00");

    let result = validate_context_dimensions(&context, &us_gaap("Revenue"), &taxonomy);

    assert!(
        result
            .findings
            .iter()
            .any(|f| f.rule_id == "XBRL.DIMENSION.INVALID_TYPED_VALUE")
    );
}

#[test]
#[allow(clippy::too_many_lines)]
fn expanded_name_identity_flows_from_taxonomy_to_instance_context() {
    let fixture_dir = tempfile::tempdir().expect("temp taxonomy fixture");
    let schema_path = fixture_dir.path().join("schema.xsd");
    let linkbase_path = fixture_dir.path().join("definition.xml");

    // The schema writes the namespace with prefix `alpha`; the linkbase binds
    // the same namespace to a different prefix `beta`. Locators use schema
    // element ids (one encoded with `alpha`, one not a QName) so only the
    // schema element index can join them to the declarations.
    std::fs::write(
        &schema_path,
        r#"<?xml version="1.0" encoding="UTF-8"?>
<xsd:schema xmlns:xsd="http://www.w3.org/2001/XMLSchema"
            xmlns:xbrli="http://www.xbrl.org/2003/instance"
            xmlns:xbrldt="http://xbrl.org/2005/xbrldt"
            xmlns:link="http://www.xbrl.org/2003/linkbase"
            xmlns:xlink="http://www.w3.org/1999/xlink"
            xmlns:alpha="http://example.com/e2e"
            targetNamespace="http://example.com/e2e"
            elementFormDefault="qualified">
  <xsd:annotation><xsd:appinfo>
    <link:linkbaseRef xlink:href="definition.xml"/>
  </xsd:appinfo></xsd:annotation>
  <xsd:element name="Table" id="alpha_Table"
               substitutionGroup="xbrldt:hypercubeItem" type="xsd:string"/>
  <xsd:element name="Axis" id="alpha_Axis"
               substitutionGroup="xbrldt:dimensionItem" type="xsd:string"/>
  <xsd:element name="Domain" id="alpha_Domain" type="xbrli:domainItemType"/>
  <xsd:element name="Member" id="e2e_member" type="xbrli:domainItemType"/>
</xsd:schema>"#,
    )
    .expect("write schema");
    std::fs::write(
        &linkbase_path,
        r#"<?xml version="1.0" encoding="UTF-8"?>
<link:linkbase xmlns:link="http://www.xbrl.org/2003/linkbase"
               xmlns:xlink="http://www.w3.org/1999/xlink"
               xmlns:beta="http://example.com/e2e">
  <link:definitionLink xlink:type="extended">
    <link:loc xlink:type="locator" xlink:label="table" xlink:href="schema.xsd#alpha_Table"/>
    <link:loc xlink:type="locator" xlink:label="axis" xlink:href="schema.xsd#alpha_Axis"/>
    <link:loc xlink:type="locator" xlink:label="domain" xlink:href="schema.xsd#alpha_Domain"/>
    <link:loc xlink:type="locator" xlink:label="member" xlink:href="schema.xsd#e2e_member"/>
    <link:definitionArc xlink:type="arc"
        xlink:arcrole="http://xbrl.org/int/dim/arcrole/hypercube-dimension"
        xlink:from="table" xlink:to="axis"/>
    <link:definitionArc xlink:type="arc"
        xlink:arcrole="http://xbrl.org/int/dim/arcrole/dimension-domain"
        xlink:from="axis" xlink:to="domain"/>
    <link:definitionArc xlink:type="arc"
        xlink:arcrole="http://xbrl.org/int/dim/arcrole/domain-member"
        xlink:from="domain" xlink:to="member" order="1"/>
  </link:definitionLink>
</link:linkbase>"#,
    )
    .expect("write linkbase");

    let taxonomy = taxonomy_loader::TaxonomyLoader::new()
        .load(&schema_path.to_string_lossy())
        .expect("load taxonomy fixture");
    let axis_key = ExpandedName::new("http://example.com/e2e", "Axis").key();
    assert!(taxonomy.dimensions.contains_key(&axis_key));

    // The instance writes the same namespace with a third prefix `gamma` and
    // a genuinely different namespace with prefix `delta`.
    let instance_xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<xbrl xmlns="http://www.xbrl.org/2003/instance"
      xmlns:xbrldi="http://xbrl.org/2006/xbrldi"
      xmlns:gamma="http://example.com/e2e"
      xmlns:delta="http://example.com/other">
  <context id="valid">
    <entity>
      <identifier scheme="http://www.sec.gov/CIK">0001234567</identifier>
      <segment>
        <xbrldi:explicitMember dimension="gamma:Axis">gamma:Member</xbrldi:explicitMember>
      </segment>
    </entity>
    <period><instant>2024-12-31</instant></period>
  </context>
  <context id="wrong-namespace-same-local">
    <entity>
      <identifier scheme="http://www.sec.gov/CIK">0001234567</identifier>
      <segment>
        <xbrldi:explicitMember dimension="gamma:Axis">delta:Member</xbrldi:explicitMember>
      </segment>
    </entity>
    <period><instant>2024-12-31</instant></period>
  </context>
</xbrl>"#;
    let contexts = parse_contexts(instance_xml).expect("parse instance contexts");
    let valid = contexts.get("valid").expect("valid context");
    let invalid = contexts
        .get("wrong-namespace-same-local")
        .expect("invalid context");

    let concept = ExpandedName::new("http://example.com/e2e", "Concept").key();
    let valid_fact = Fact {
        concept: concept.clone(),
        context_ref: "valid".to_string(),
        unit_ref: None,
        decimals: None,
        value: "1".to_string(),
        member: String::new(),
        ..Fact::default()
    };
    let valid_results = validate_fact_dimensions(&[valid_fact], &contexts, &taxonomy);
    assert!(
        valid_results
            .iter()
            .all(|result| result.findings.is_empty()),
        "valid dimension-member pair should pass: {valid_results:?}"
    );

    let invalid_result = validate_context_dimensions(invalid, &concept, &taxonomy);
    assert!(
        invalid_result
            .findings
            .iter()
            .any(|finding| finding.rule_id == "XBRL.DIMENSION.INVALID_MEMBER"),
        "member from a different namespace with the same local name must fail: {:?}",
        invalid_result.findings
    );
    assert_eq!(
        validate_context_dimensions(valid, &concept, &taxonomy).findings,
        Vec::new()
    );
}

#[test]
fn information_alone_is_not_an_error_in_the_dimension_summary() {
    let tax = create_test_typed_taxonomy("xs:anyURI");
    let context = create_test_context_with_typed_dim("info", "item");
    let mut result = validate_context_dimensions(&context, &us_gaap("Revenue"), &tax);
    let info = summarize_results(std::slice::from_ref(&result));
    assert_eq!((info.contexts_with_errors, info.total_findings), (0, 1));
    result
        .findings
        .push(ValidationFinding::new("example", "error", "missing"));
    let both = summarize_results(&[result]);
    assert_eq!((both.contexts_with_errors, both.total_findings), (1, 2));
}
