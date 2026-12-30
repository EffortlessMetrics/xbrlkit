//! Given-step handlers.

use anyhow::Context;
use scenario_contract::ScenarioRecord;
use xbrlkit_contexts::{EntityIdentifier, Period};

use crate::{Step, World, package_readiness, test_fixtures};

#[allow(clippy::too_many_lines)]
pub(crate) fn handle_given(
    world: &mut World,
    scenario: &ScenarioRecord,
    step: &Step,
) -> anyhow::Result<bool> {
    if let Some(profile_id) = step.text.strip_prefix("the profile pack \"") {
        let profile_id = profile_id.trim_end_matches('"').to_string();
        if scenario.profile_pack.as_deref() != Some(profile_id.as_str()) {
            anyhow::bail!(
                "feature file profile pack {profile_id} does not match scenario metadata"
            );
        }
        world.profile_id = Some(profile_id);
        return Ok(true);
    }

    if step.text.starts_with("an inline XBRL document with fact ") {
        let (concept, value) = parse_inline_fact_step(&step.text)?;
        world.numeric_validation_context.facts.clear();
        world.numeric_validation_context.findings.clear();
        world.numeric_validation_context.current_finding = None;
        world
            .numeric_validation_context
            .facts
            .push(xbrlkit_report_types::Fact {
                concept,
                context_ref: "ctx-1".to_string(),
                unit_ref: None,
                decimals: None,
                value,
                member: String::new(),
                ..xbrlkit_report_types::Fact::default()
            });
        return Ok(true);
    }

    if let Some(fixture) = step
        .text
        .strip_prefix("the fixture directory \"")
        .or_else(|| step.text.strip_prefix("the fixture \""))
    {
        let fixture = fixture.trim_end_matches('"');
        if !scenario
            .fixtures
            .iter()
            .any(|candidate| candidate == fixture)
        {
            anyhow::bail!("feature file fixture {fixture} does not match scenario metadata");
        }
        world
            .fixture_dirs
            .push(world.repo_root.join("fixtures").join(fixture));
        return Ok(true);
    }

    // Dimension-related Given steps
    if step.text == "the taxonomy has dimension definitions" {
        // Stub - implement actual taxonomy loading when needed
        return Ok(true);
    }

    if step.text == "the taxonomy has domain hierarchies" {
        // Stub - implement actual taxonomy loading when needed
        return Ok(true);
    }

    if step.text == "the taxonomy has hypercube definitions" {
        // Stub - implement actual taxonomy loading when needed
        return Ok(true);
    }

    if let Some(dimension) = step
        .text
        .strip_prefix("a context with dimension \"")
        .or_else(|| {
            step.text
                .strip_prefix("a context with unknown dimension \"")
        })
    {
        world.dimension_context.dimension = Some(test_fixtures::expand_test_qname(
            dimension.trim_end_matches('"'),
        ));
        return Ok(true);
    }

    if let Some(member) = step
        .text
        .strip_prefix("the member \"")
        .or_else(|| step.text.strip_prefix("an invalid member \""))
    {
        let member = test_fixtures::expand_test_qname(member.trim_end_matches('"'));
        world.dimension_context.member = Some(member.clone());
        // Keep the explicit member addressable after a later typed value
        // overwrites the shared `member` field (mixed explicit+typed contexts).
        world.dimension_context.explicit_member = Some(member);
        return Ok(true);
    }

    if let Some(concept) = step.text.strip_prefix("a fact for concept \"") {
        world.dimension_context.concept = Some(concept.trim_end_matches('"').to_string());
        return Ok(true);
    }

    if let Some(rest) = step.text.strip_prefix("a fact with concept \"") {
        let (concept, member) = rest
            .split_once("\" and member \"")
            .context("invalid validation finding fact specification")?;
        let member = member
            .strip_suffix('"')
            .context("missing validation finding fact member")?;
        world.finding_constructor_context.fact = Some(xbrlkit_report_types::Fact {
            concept: concept.to_string(),
            context_ref: "ctx-1".to_string(),
            unit_ref: None,
            decimals: None,
            value: "1000".to_string(),
            member: member.to_string(),
            ..xbrlkit_report_types::Fact::default()
        });
        return Ok(true);
    }

    if let Some(rest) = step
        .text
        .strip_prefix("a dimension-member pair with dimension \"")
    {
        let (dimension, member) = rest
            .split_once("\" and member \"")
            .context("invalid validation finding dimension-member specification")?;
        let member = member
            .strip_suffix('"')
            .context("missing validation finding dimension member")?;
        world.finding_constructor_context.dimension = Some(dimension.to_string());
        world.finding_constructor_context.member = Some(member.to_string());
        return Ok(true);
    }

    if let Some(dimension) = step.text.strip_prefix("the concept requires dimension \"") {
        world.dimension_context.required_dimension = Some(test_fixtures::expand_test_qname(
            dimension.trim_end_matches('"'),
        ));
        return Ok(true);
    }

    if step.text == "a context without that dimension" {
        // Ensure dimension is not set (or clear it)
        world.dimension_context.dimension = None;
        return Ok(true);
    }

    // Typed dimension Given steps
    if let Some(dimension) = step
        .text
        .strip_prefix("a context with typed dimension \"")
        .and_then(|rest| rest.strip_suffix("\" in segment"))
    {
        let dimension = test_fixtures::expand_test_qname(dimension);
        world.dimension_context.dimension = Some(dimension.clone());
        world.dimension_context.typed_dimension = Some(dimension);
        world.dimension_context.typed_in_segment = true;
        return Ok(true);
    }

    if let Some(dimension) = step.text.strip_prefix("a typed dimension \"") {
        world.dimension_context.typed_dimension = Some(test_fixtures::expand_test_qname(
            dimension.trim_end_matches('"'),
        ));
        return Ok(true);
    }

    if let Some(dimension) = step.text.strip_prefix("a context with typed dimension \"") {
        let rest = dimension.trim_end_matches('"');
        // Handle "dim:Axis" of type "xs:type" format
        if let Some((dim, type_part)) = rest.split_once("\" of type \"") {
            let dim = test_fixtures::expand_test_qname(dim);
            world.dimension_context.dimension = Some(dim.clone());
            world.dimension_context.typed_dimension = Some(dim);
            world.dimension_context.typed_value_type = Some(type_part.to_string());
        } else {
            let dimension = test_fixtures::expand_test_qname(rest);
            world.dimension_context.dimension = Some(dimension.clone());
            world.dimension_context.typed_dimension = Some(dimension);
        }
        return Ok(true);
    }

    if let Some(value) = step.text.strip_prefix("the typed member value \"") {
        world.dimension_context.member = Some(value.trim_end_matches('"').to_string());
        return Ok(true);
    }

    // Bundle-related Given steps
    if step.text == "the feature grid is compiled" {
        // Grid is already loaded in World, just verify it's not empty
        if world.grid.scenarios.is_empty() {
            anyhow::bail!("feature grid is empty");
        }
        return Ok(true);
    }

    // Feature grid Given steps
    if step.text == "the repo has feature sidecars" {
        // Check that at least one .meta.yaml file exists in specs/features
        let features_root = world.repo_root.join("specs/features");
        let has_sidecars = walkdir::WalkDir::new(&features_root)
            .into_iter()
            .filter_map(Result::ok)
            .any(|entry: walkdir::DirEntry| {
                let path = entry.path();
                path.extension().is_some_and(|ext| ext == "yaml")
                    && path
                        .file_name()
                        .and_then(|n: &std::ffi::OsStr| n.to_str())
                        .is_some_and(|n: &str| n.ends_with(".meta.yaml"))
            });
        if !has_sidecars {
            anyhow::bail!("no feature sidecars found in {}", features_root.display());
        }
        return Ok(true);
    }

    // Cockpit pack Given steps
    if step.text == "a validation report receipt" {
        world.validation_receipt = Some(xbrlkit_receipts::Receipt::new(
            "validation.report",
            "synthetic-subject",
            xbrlkit_receipts::RunResult::Success,
        ));
        return Ok(true);
    }

    // CLI Given steps
    if step.text == "a SEC profile is configured" {
        world.profile_id = Some("sec/efm-77/opco".to_string());
        return Ok(true);
    }

    // Alpha check Given steps
    if step.text == "the active alpha scenarios are implemented" {
        // Parse feature files to verify scenarios with @alpha-active tag exist
        let features_root = world.repo_root.join("specs/features");
        let mut has_alpha_scenarios = false;

        for entry in walkdir::WalkDir::new(&features_root)
            .into_iter()
            .filter_map(Result::ok)
        {
            if !entry.file_type().is_file() {
                continue;
            }
            let path = entry.path();
            if path.extension().is_none_or(|ext| ext != "feature") {
                continue;
            }

            if let Ok(content) = std::fs::read_to_string(path) {
                // Check for @alpha-active tag in the file
                if content.contains("@alpha-active") {
                    has_alpha_scenarios = true;
                    break;
                }
            }
        }

        if !has_alpha_scenarios {
            anyhow::bail!("no scenarios with @alpha-active tag found in feature files");
        }
        return Ok(true);
    }

    // Context completeness Given steps
    if step.text.starts_with("an XBRL report with context ")
        || step.text.starts_with("an XBRL report with contexts ")
    {
        // Parse contexts from the step text
        // Format: "an XBRL report with context \"ctx-1\"" or "an XBRL report with contexts \"ctx-1\" and \"ctx-2\""
        let contexts = parse_quoted_strings(&step.text)
            .context("invalid context specification: unbalanced quotes")?;
        if contexts.is_empty() || contexts.iter().any(|id| id.trim().is_empty()) {
            anyhow::bail!("expected quoted context IDs in {}", step.text);
        }

        for ctx_id in contexts {
            let context = xbrlkit_contexts::Context {
                id: xbrlkit_contexts::normalize_context_id(&ctx_id),
                entity: EntityIdentifier {
                    scheme: "http://www.sec.gov/CIK".to_string(),
                    value: "0000320193".to_string(),
                },
                entity_segment: None,
                period: Period::Instant("2024-12-31".to_string()),
                scenario: None,
            };
            world.context_completeness_context.contexts.push(context);
        }
        return Ok(true);
    }

    if step.text.starts_with("a fact referencing concept ") {
        // Parse: "a fact referencing concept \"us-gaap:Revenue\" with context \"ctx-1\""
        if let Some((concept, context_ref)) = parse_fact_concept_and_context(&step.text) {
            let fact = xbrlkit_report_types::Fact {
                concept,
                context_ref,
                unit_ref: None,
                decimals: None,
                value: "1000".to_string(),
                member: String::new(),
                ..xbrlkit_report_types::Fact::default()
            };
            world.context_completeness_context.facts.push(fact);
            return Ok(true);
        }
        anyhow::bail!("invalid fact specification: {}", step.text);
    }

    if step.text.starts_with("facts referencing concepts ") {
        // Parse: "facts referencing concepts \"us-gaap:Revenue\" and \"us-gaap:Assets\" with contexts \"ctx-1\" and \"ctx-2\""
        // For simplicity, we'll create facts for each concept-context pair
        // Parse all quoted strings
        let quoted = parse_quoted_strings(&step.text)
            .context("invalid fact specification: unbalanced quotes")?;

        if quoted.len() >= 2 {
            // First half are concepts, second half are contexts
            let mid = quoted.len() / 2;
            let concepts = &quoted[..mid];
            let contexts = &quoted[mid..];

            for (i, concept) in concepts.iter().enumerate() {
                let context_ref = contexts
                    .get(i)
                    .or_else(|| contexts.first())
                    .map_or("ctx-1", String::as_str);
                let fact = xbrlkit_report_types::Fact {
                    concept: concept.clone(),
                    context_ref: context_ref.to_string(),
                    unit_ref: None,
                    decimals: None,
                    value: "1000".to_string(),
                    member: String::new(),
                    ..xbrlkit_report_types::Fact::default()
                };
                world.context_completeness_context.facts.push(fact);
            }
        }
        return Ok(true);
    }

    // Decimal precision Given steps
    if step.text.starts_with("a numeric fact with value ") {
        // Clear previous state for standalone decimal precision scenarios
        world.context_completeness_context.facts.clear();
        world.context_completeness_context.contexts.clear();
        world.context_completeness_context.findings.clear();

        // Parse: "a numeric fact with value "1234.56" and decimals "INF""
        let quoted = parse_quoted_strings(&step.text)
            .context("invalid numeric fact specification: unbalanced quotes")?;

        if quoted.len() >= 2 {
            let value = &quoted[0];
            let decimals = &quoted[1];
            let fact = xbrlkit_report_types::Fact {
                concept: "us-gaap:TestConcept".to_string(),
                context_ref: "ctx-1".to_string(),
                unit_ref: Some("usd".to_string()),
                decimals: Some(decimals.clone()),
                value: value.clone(),
                member: String::new(),
                ..xbrlkit_report_types::Fact::default()
            };
            world.context_completeness_context.facts.push(fact);
            return Ok(true);
        }
        anyhow::bail!("invalid numeric fact specification: {}", step.text);
    }

    // Streaming parser Given steps
    if step.text == "the xbrl-stream crate is available" {
        // Verify the crate exists and can be used
        world.streaming_state.use_streaming = true;
        return Ok(true);
    }

    if let Some(rest) = step.text.strip_prefix("an XBRL filing with ") {
        // Parse: "an XBRL filing with 20000 facts" (a trailing `+` is allowed).
        let facts: usize = rest
            .strip_suffix(" facts")
            .or_else(|| rest.strip_suffix(" facts+"))
            .map(|count| count.trim_end_matches('+'))
            .with_context(|| {
                format!(
                    "invalid fact count in step (expected \"N facts\"): {}",
                    step.text
                )
            })?
            .parse()
            .with_context(|| format!("invalid fact count in step: {}", step.text))?;
        world.streaming_state.fact_count = Some(facts);
        world.streaming_state.missing_every = None;
        return Ok(true);
    }

    if step.text.starts_with("an XBRL filing larger than ") {
        // Parse: "an XBRL filing larger than 100MB"
        let mb_str = step
            .text
            .strip_prefix("an XBRL filing larger than ")
            .and_then(|s| s.strip_suffix("MB"))
            .or_else(|| {
                step.text
                    .strip_prefix("an XBRL filing larger than ")
                    .and_then(|s| s.strip_suffix("mb"))
            });
        if let Some(mb) = mb_str {
            let mb: f64 = mb.parse().with_context(|| {
                format!(
                    "invalid file size in step (expected a number): {}",
                    step.text
                )
            })?;
            world.streaming_state.file_size_mb = Some(mb);
            return Ok(true);
        }
        anyhow::bail!("invalid file size specification: {}", step.text);
    }

    if step.text.starts_with("an XBRL filing smaller than ") {
        // Parse: "an XBRL filing smaller than 10MB"
        let mb_str = step
            .text
            .strip_prefix("an XBRL filing smaller than ")
            .and_then(|s| s.strip_suffix("MB"))
            .or_else(|| {
                step.text
                    .strip_prefix("an XBRL filing smaller than ")
                    .and_then(|s| s.strip_suffix("mb"))
            });
        if let Some(mb) = mb_str {
            let mb: f64 = mb.parse().with_context(|| {
                format!(
                    "invalid file size in step (expected a number): {}",
                    step.text
                )
            })?;
            world.streaming_state.file_size_mb = Some(mb);
            world.streaming_state.use_streaming = true; // Always available as option
            return Ok(true);
        }
        anyhow::bail!("invalid file size specification: {}", step.text);
    }

    if step.text.starts_with("a large XBRL filing with ") {
        // Parse: "a large XBRL filing with 1000+ facts"
        if let Some(facts_str) = step.text.strip_prefix("a large XBRL filing with ") {
            let facts = facts_str
                .split('+')
                .next()
                .and_then(|s| s.trim().parse().ok())
                .with_context(|| {
                    format!(
                        "invalid fact count in step (expected a number): {}",
                        step.text
                    )
                })?;
            world.streaming_state.fact_count = Some(facts);
            world.streaming_state.file_size_mb = Some(50.0); // Assume large
            return Ok(true);
        }
        anyhow::bail!("invalid fact count specification: {}", step.text);
    }

    if step.text == "some facts reference non-existent contexts" {
        // Every second generated fact will reference an undefined context.
        world.streaming_state.missing_every = Some(2);
        return Ok(true);
    }

    if step.text == "a streaming parser with a custom handler" {
        world.streaming_state.use_streaming = true;
        world.streaming_state.facts_processed.clear();
        world.streaming_state.contexts_collected.clear();
        world.streaming_state.units_collected.clear();
        return Ok(true);
    }

    if step.text == "the workspace manifests declare their publication metadata" {
        let inventory = package_readiness::load_workspace_inventory(&world.repo_root)?;
        world.streaming_state.publishable_packages = inventory.publishable_names();
        world.streaming_state.private_packages = inventory.private_names();
        world.streaming_state.package_inventory = Some(inventory);
        return Ok(true);
    }
    // Taxonomy loader Given steps
    if step.text == "the taxonomy loader is available" {
        // Normal acceptance never opens a socket, regardless of which Cargo
        // features other workspace consumers enable.
        world.taxonomy_loader_context.loader = Some(taxonomy_loader::TaxonomyLoader::offline());
        return Ok(true);
    }

    if step.text == "a taxonomy schema with dimension elements" {
        world.load_fixture_schema();
        return Ok(true);
    }

    if step.text == "a taxonomy definition linkbase with domain members" {
        world.load_fixture_schema();
        return Ok(true);
    }

    if step.text == "a taxonomy with typed dimensions" {
        world.load_fixture_schema();
        return Ok(true);
    }

    if step.text == "a taxonomy with hypercube elements" {
        world.load_fixture_schema();
        return Ok(true);
    }

    if step.text == "a taxonomy URL to load" {
        // Real URL-shaped entrypoint served from deterministic offline content,
        // so the scenario exercises cache behaviour without network access.
        let url = "https://example.com/remote/schema.xsd".to_string();
        world.taxonomy_loader_context.url = Some(url);
        world.taxonomy_loader_context.schema_path =
            Some("fixtures/synthetic/taxonomy/remote-01/schema.xsd".to_string());
        return Ok(true);
    }

    if step.text == "a cache directory is configured" {
        let cache_dir = std::env::temp_dir().join("xbrlkit_taxonomy_cache");
        let _ = std::fs::create_dir_all(&cache_dir);
        world.taxonomy_loader_context.cache_dir = Some(cache_dir.clone());

        let url = world
            .taxonomy_loader_context
            .url
            .clone()
            .unwrap_or_else(|| "https://example.com/remote/schema.xsd".to_string());
        let content = std::fs::read_to_string(
            world
                .repo_root
                .join("fixtures/synthetic/taxonomy/remote-01/schema.xsd"),
        )
        .context("remote fixture schema is required by the cache scenario")?;

        world.taxonomy_loader_context.loader = Some(
            taxonomy_loader::TaxonomyLoader::with_cache_dir_and_offline_content(
                &cache_dir, url, content,
            ),
        );
        return Ok(true);
    }

    if step.text == "a taxonomy schema that imports another schema" {
        world.load_fixture_schema();
        return Ok(true);
    }

    if step.text == "a loaded taxonomy with dimension definitions" {
        // Simulate loading a taxonomy with dimensions
        let taxonomy = test_fixtures::scenario_taxonomy();

        world.taxonomy_loader_context.taxonomy = Some(taxonomy);
        world.taxonomy_loader_context.loaded = true;
        return Ok(true);
    }

    Ok(false)
}

pub(crate) fn parse_inline_fact_step(step: &str) -> anyhow::Result<(String, String)> {
    let remainder = step
        .strip_prefix("an inline XBRL document with fact ")
        .context("inline fact step has an invalid prefix")?;
    let (concept, value) = remainder
        .split_once("\" valued \"")
        .context("inline fact step must contain a quoted concept and value")?;
    let concept = concept
        .strip_prefix('"')
        .context("inline fact concept must be quoted")?;
    let value = value
        .strip_suffix('"')
        .context("inline fact value must be quoted")?;
    if concept.is_empty() || value.is_empty() {
        anyhow::bail!("inline fact concept and value must not be empty");
    }
    Ok((concept.to_string(), value.to_string()))
}

/// Select scenarios matching a selector (`scenario_id`, `ac_id`, `req_id`, or tag)
/// Extracts balanced double-quoted substrings in order. Unbalanced quotes
/// are an error rather than silently producing shifted fields.
fn parse_quoted_strings(text: &str) -> anyhow::Result<Vec<String>> {
    let mut quoted = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find('"') {
        let after_open = &rest[start + 1..];
        let Some(end) = after_open.find('"') else {
            anyhow::bail!("invalid quoted specification (unbalanced quotes): {text}");
        };
        quoted.push(after_open[..end].to_string());
        rest = &after_open[end + 1..];
    }
    Ok(quoted)
}

/// Splits `a fact referencing concept "C" with context "R"` into its parts.
fn parse_fact_concept_and_context(text: &str) -> Option<(String, String)> {
    let quoted = parse_quoted_strings(text).ok()?;
    if quoted.len() < 2 {
        return None;
    }
    Some((quoted[0].clone(), quoted[1].clone()))
}
