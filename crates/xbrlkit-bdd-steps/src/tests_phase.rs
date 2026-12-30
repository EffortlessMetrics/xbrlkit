//! Step-handler regression tests.

use crate::handlers::given::{handle_given, parse_inline_fact_step};
use crate::handlers::when::{handle_when, synthesize_dimension_context_xml};
use crate::support::{assert_declared_inputs_match, resolved_within_root};
use crate::test_fixtures;
use crate::{DimensionContext, Step, World};
use scenario_contract::{FeatureGrid, ScenarioRecord};
use std::path::{Path, PathBuf};

fn typed_only_context() -> DimensionContext {
    let axis = test_fixtures::expand_test_qname("dim:CustomerAxis");
    DimensionContext {
        dimension: Some(axis.clone()),
        member: Some("CUST-12345".to_string()),
        typed_dimension: Some(axis),
        ..DimensionContext::default()
    }
}

fn mixed_context() -> DimensionContext {
    DimensionContext {
        dimension: Some(test_fixtures::expand_test_qname(
            "us-gaap:StatementScenarioAxis",
        )),
        explicit_member: Some(test_fixtures::expand_test_qname(
            "us-gaap:ScenarioActualMember",
        )),
        typed_dimension: Some(test_fixtures::expand_test_qname("dim:ProductAxis")),
        member: Some("PROD-789".to_string()),
        ..DimensionContext::default()
    }
}

#[test]
fn synthesized_typed_context_parses_with_typed_member() {
    let xml = synthesize_dimension_context_xml(&typed_only_context());
    let parsed = xbrlkit_contexts::parse_contexts(&xml).expect("synthesized XML must parse");
    let contexts: Vec<_> = parsed.iter().collect();
    assert_eq!(contexts.len(), 1);
    let members = xbrlkit_contexts::get_dimensional_members(contexts[0]);
    assert_eq!(members.len(), 1);
    assert!(members[0].is_typed);
    assert_eq!(
        members[0].dimension,
        test_fixtures::expand_test_qname("dim:CustomerAxis")
    );
    assert_eq!(members[0].typed_value, Some("CUST-12345".to_string()));
}

#[test]
fn synthesized_mixed_context_keeps_explicit_and_typed_apart() {
    let xml = synthesize_dimension_context_xml(&mixed_context());
    let parsed = xbrlkit_contexts::parse_contexts(&xml).expect("synthesized XML must parse");
    let contexts: Vec<_> = parsed.iter().collect();
    let members = xbrlkit_contexts::get_dimensional_members(contexts[0]);
    let explicit = members
        .iter()
        .find(|m| !m.is_typed)
        .expect("explicit member");
    let typed = members.iter().find(|m| m.is_typed).expect("typed member");
    assert_eq!(
        explicit.dimension,
        test_fixtures::expand_test_qname("us-gaap:StatementScenarioAxis")
    );
    assert_eq!(
        explicit.member,
        test_fixtures::expand_test_qname("us-gaap:ScenarioActualMember")
    );
    assert_eq!(
        typed.dimension,
        test_fixtures::expand_test_qname("dim:ProductAxis")
    );
    assert_eq!(typed.typed_value, Some("PROD-789".to_string()));
}

#[test]
fn synthesized_segment_context_places_typed_member_in_segment() {
    let mut ctx = typed_only_context();
    ctx.typed_dimension = Some(test_fixtures::expand_test_qname("dim:EntityIdentifierAxis"));
    ctx.member = Some("ENT-98765".to_string());
    ctx.typed_in_segment = true;
    let xml = synthesize_dimension_context_xml(&ctx);
    let parsed = xbrlkit_contexts::parse_contexts(&xml).expect("synthesized XML must parse");
    let contexts: Vec<_> = parsed.iter().collect();
    let segment_members = contexts[0]
        .entity_segment
        .as_ref()
        .expect("segment container")
        .dimensions
        .iter()
        .filter(|m| m.is_typed)
        .count();
    assert_eq!(segment_members, 1);
    assert!(
        contexts[0]
            .scenario
            .as_ref()
            .is_none_or(|s| s.dimensions.iter().all(|m| !m.is_typed))
    );
}

#[test]
fn synthesized_empty_typed_value_parses_to_empty() {
    let mut ctx = typed_only_context();
    ctx.member = Some(String::new());
    let xml = synthesize_dimension_context_xml(&ctx);
    let parsed = xbrlkit_contexts::parse_contexts(&xml).expect("synthesized XML must parse");
    let contexts: Vec<_> = parsed.iter().collect();
    let members = xbrlkit_contexts::get_dimensional_members(contexts[0]);
    assert_eq!(members.len(), 1);
    assert_eq!(members[0].typed_value, Some(String::new()));
}

fn world_with_fixture_dirs(
    repo_root: PathBuf,
    dirs: Vec<PathBuf>,
    fixtures: Vec<&str>,
) -> (World, ScenarioRecord) {
    let mut world = World::new(repo_root, FeatureGrid::default());
    world.fixture_dirs.extend(dirs);
    let scenario = ScenarioRecord {
        fixtures: fixtures.into_iter().map(str::to_string).collect(),
        ..ScenarioRecord::default()
    };
    (world, scenario)
}

#[test]
fn declared_fixture_under_repository_root_matches_metadata() {
    let repo_root = PathBuf::from("repo-root");
    let fixture = "synthetic/fixture-01";
    let (world, scenario) = world_with_fixture_dirs(
        repo_root.clone(),
        vec![repo_root.join("fixtures").join(fixture)],
        vec![fixture],
    );

    assert_declared_inputs_match(&world, &scenario).expect("in-root fixture must validate");
}

#[test]
fn declared_fixture_outside_repository_root_returns_error() {
    let repo_root = PathBuf::from("repo-root");
    let (world, scenario) =
        world_with_fixture_dirs(repo_root, vec![PathBuf::from("outside/fixture-01")], vec![]);

    let error = assert_declared_inputs_match(&world, &scenario)
        .expect_err("an external fixture path must be rejected");
    assert!(
        error
            .to_string()
            .contains("outside repository fixture root"),
        "unexpected fixture validation error: {error}"
    );
}

#[test]
fn declared_fixture_with_parent_component_returns_error() {
    let repo_root = PathBuf::from("repo-root");
    let fixture = "../outside/fixture-01";
    let (world, scenario) = world_with_fixture_dirs(
        repo_root.clone(),
        vec![repo_root.join("fixtures").join(fixture)],
        vec![fixture],
    );

    let error = assert_declared_inputs_match(&world, &scenario)
        .expect_err("a parent-directory fixture path must be rejected");
    assert!(
        error
            .to_string()
            .contains("outside repository fixture root"),
        "unexpected fixture validation error: {error}"
    );
}

#[test]
fn resolved_within_root_rejects_lexical_escapes() {
    let root = Path::new("/repo/fixtures");
    assert!(resolved_within_root(
        Path::new("/repo/fixtures/synthetic/x"),
        root
    ));
    // Lexical escapes never resolve inside, even when nothing exists.
    assert!(!resolved_within_root(
        Path::new("/repo/fixtures/../outside/x"),
        root
    ));
    assert!(!resolved_within_root(Path::new("/elsewhere/x"), root));
}

/// Symlink escapes are rejected after canonicalization. Skipped when
/// the platform denies link creation (no privilege), since the lexical
/// and pure-containment checks above still pin the logic.
#[test]
fn fixture_symlink_escape_is_rejected_after_canonicalization() {
    let base = std::env::temp_dir().join("xbrlkit-fixture-symlink-test");
    let _ = std::fs::remove_dir_all(&base);
    let root = base.join("repo").join("fixtures");
    let outside = base.join("outside");
    std::fs::create_dir_all(&root).expect("create fixture root");
    std::fs::create_dir_all(&outside).expect("create outside dir");

    #[cfg(unix)]
    let linked = std::os::unix::fs::symlink(&outside, root.join("linked"));
    #[cfg(windows)]
    let linked = std::os::windows::fs::symlink_dir(&outside, root.join("linked"));
    #[cfg(not(any(unix, windows)))]
    let linked: std::io::Result<()> = Ok(());

    if linked.is_err() {
        let _ = std::fs::remove_dir_all(&base);
        eprintln!("skipping symlink test: link creation not permitted");
        return;
    }

    let escaped = root.join("linked");
    assert!(
        !resolved_within_root(&escaped, &root),
        "symlinked fixture path must not resolve inside the root"
    );
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn parse_inline_fact_step_splits_concept_and_value() {
    let (concept, value) = parse_inline_fact_step(
        "an inline XBRL document with fact \"dei:EntityCommonStockSharesOutstanding\" valued \"-1000\"",
    )
    .expect("valid inline fact step");
    assert_eq!(concept, "dei:EntityCommonStockSharesOutstanding");
    assert_eq!(value, "-1000");
}

#[test]
fn parse_inline_fact_step_rejects_malformed_steps() {
    for step in [
        "an inline XBRL document with fact dei:Concept valued \"1\"",
        "an inline XBRL document with fact \"dei:Concept\" valued 1",
        "an inline XBRL document with fact \"\" valued \"1\"",
        "an inline XBRL document with fact \"dei:Concept\" valued \"\"",
    ] {
        assert!(
            parse_inline_fact_step(step).is_err(),
            "malformed step unexpectedly parsed: {step}"
        );
    }
}

fn run_given(world: &mut World, text: &str) {
    let handled = handle_given(
        world,
        &ScenarioRecord::default(),
        &Step {
            text: text.to_string(),
            table: Vec::new(),
        },
    )
    .expect("given step must not error");
    assert!(handled, "step was not handled: {text}");
}

fn run_given_err(world: &mut World, text: &str) -> String {
    handle_given(
        world,
        &ScenarioRecord::default(),
        &Step {
            text: text.to_string(),
            table: Vec::new(),
        },
    )
    .expect_err("malformed step unexpectedly passed")
    .to_string()
}

#[test]
fn malformed_streaming_inputs_fail_with_context() {
    let mut world = World::new(PathBuf::from("."), FeatureGrid::default());
    for (text, fragment) in [
        (
            "an XBRL filing larger than bigMB",
            "invalid file size in step",
        ),
        (
            "an XBRL filing smaller than hugeMB",
            "invalid file size in step",
        ),
        (
            "a large XBRL filing with many+ facts",
            "invalid fact count in step",
        ),
    ] {
        let error = run_given_err(&mut world, text);
        assert!(
            error.contains(fragment),
            "missing context in error for {text:?}: {error}"
        );
    }
}

#[test]
fn document_validation_records_negative_value_findings() {
    let mut world = World::new(PathBuf::from("."), FeatureGrid::default());
    let scenario = ScenarioRecord::default();
    run_given(
        &mut world,
        "an inline XBRL document with fact \"us-gaap:CommonStockSharesOutstanding\" valued \"-100\"",
    );
    let handled = handle_when(
        &mut world,
        &scenario,
        &Step {
            text: "the document is validated".to_string(),
            table: Vec::new(),
        },
    )
    .expect("validation step must not error");
    assert!(handled);
    assert!(
        world
            .numeric_validation_context
            .findings
            .iter()
            .any(|f| f.rule_id.contains("NEGATIVE_VALUE")),
        "expected a negative-value finding, got {:?}",
        world.numeric_validation_context.findings
    );
}

#[test]
fn dimension_and_member_prefix_variants_update_context() {
    let mut world = World::new(PathBuf::from("."), FeatureGrid::default());

    run_given(&mut world, "a context with dimension \"us-gaap:Axis\"");
    assert_eq!(
        world.dimension_context.dimension.as_deref(),
        Some(test_fixtures::expand_test_qname("us-gaap:Axis").as_str())
    );

    run_given(
        &mut world,
        "a context with unknown dimension \"custom:Axis\"",
    );
    assert_eq!(
        world.dimension_context.dimension.as_deref(),
        Some(test_fixtures::expand_test_qname("custom:Axis").as_str())
    );

    run_given(&mut world, "the member \"us-gaap:Member\"");
    assert_eq!(
        world.dimension_context.member.as_deref(),
        Some(test_fixtures::expand_test_qname("us-gaap:Member").as_str())
    );
    assert_eq!(
        world.dimension_context.explicit_member.as_deref(),
        Some(test_fixtures::expand_test_qname("us-gaap:Member").as_str())
    );

    run_given(&mut world, "an invalid member \"custom:BadMember\"");
    assert_eq!(
        world.dimension_context.member.as_deref(),
        Some(test_fixtures::expand_test_qname("custom:BadMember").as_str())
    );
    assert_eq!(
        world.dimension_context.explicit_member.as_deref(),
        Some(test_fixtures::expand_test_qname("custom:BadMember").as_str())
    );
}

#[test]
fn plural_context_steps_require_quoted_ids_and_an_exact_error_count() {
    let mut world = World::new(PathBuf::from("."), FeatureGrid::default());
    let scenario = ScenarioRecord::default();
    let step = |text: &str| Step {
        text: text.to_string(),
        table: Vec::new(),
    };
    for malformed in [
        "an XBRL report with contexts x and y",
        r#"an XBRL report with context """#,
    ] {
        assert!(run_given_err(&mut world, malformed).contains("expected quoted context IDs"));
    }
    run_given(&mut world, r#"an XBRL report with contexts "a" and "b""#);
    assert_eq!(world.context_completeness_context.contexts.len(), 2);
    run_given(
        &mut world,
        r#"facts referencing concepts "c:X" and "c:Y" with contexts "x" and "y""#,
    );
    assert!(
        handle_when(
            &mut world,
            &scenario,
            &step("context completeness validation runs")
        )
        .expect("validation runs")
    );
    let check = |world: &mut World, count: &str| {
        crate::handlers::then::handle_then(
            world,
            &scenario,
            &step(&format!("{count} context-missing errors are reported")),
        )
    };
    check(&mut world, "2").expect("two missing contexts");
    assert!(check(&mut world, "1").is_err());
    assert!(check(&mut world, "two").is_err());
    world.context_completeness_context.findings[0].severity = "warning".to_string();
    assert!(check(&mut world, "2").is_err());
    check(&mut world, "1").expect("count only errors");
}
