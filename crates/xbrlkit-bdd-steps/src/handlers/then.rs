//! Then-step handlers.

use anyhow::Context;
use scenario_contract::ScenarioRecord;
use scenario_runner::{
    ensure_ixds_member_count, ensure_report_concept_set, ensure_report_contains_rule,
    ensure_report_does_not_contain_rule, ensure_report_fact_count,
    ensure_report_has_no_error_findings, ensure_taxonomy_resolution_resolves_at_least,
    ensure_taxonomy_resolution_succeeds,
};
use xbrlkit_taxonomy_types::Dimension;

use crate::support::{assert_declared_inputs_match, execution};
use crate::{Step, World, streaming_fixtures, test_fixtures};

fn ensure_empty_findings<T: std::fmt::Debug>(
    findings: &[T],
    message_prefix: &str,
) -> anyhow::Result<()> {
    if !findings.is_empty() {
        anyhow::bail!("{message_prefix}{findings:?}");
    }
    Ok(())
}

#[allow(clippy::too_many_lines)]
pub(crate) fn handle_then(
    world: &mut World,
    scenario: &ScenarioRecord,
    step: &Step,
) -> anyhow::Result<()> {
    if step.text == "the validation report has no findings with severity \"error\"" {
        if world
            .numeric_validation_context
            .findings
            .iter()
            .any(|finding| finding.severity == "error")
        {
            anyhow::bail!(
                "expected no error findings but got: {:?}",
                world.numeric_validation_context.findings
            );
        }
        return Ok(());
    }

    if let Some(rest) = step
        .text
        .strip_prefix("the fact finding serializes member \"")
    {
        let (expected_member, expected_subject) = rest
            .split_once("\" and subject \"")
            .context("invalid fact finding serialization assertion")?;
        let expected_subject = expected_subject
            .strip_suffix('"')
            .context("missing expected fact finding subject")?;
        let finding = world
            .finding_constructor_context
            .fact_finding
            .as_ref()
            .context("fact finding was not constructed")?;
        if finding.get("member").and_then(serde_json::Value::as_str) != Some(expected_member)
            || finding.get("subject").and_then(serde_json::Value::as_str) != Some(expected_subject)
        {
            anyhow::bail!(
                "expected fact finding member/subject ({expected_member}, {expected_subject}), got {finding}"
            );
        }
        return Ok(());
    }

    if let Some(rest) = step
        .text
        .strip_prefix("the dimension finding serializes member \"")
    {
        let (expected_member, expected_subject) = rest
            .split_once("\" and subject \"")
            .context("invalid dimension finding serialization assertion")?;
        let expected_subject = expected_subject
            .strip_suffix('"')
            .context("missing expected dimension finding subject")?;
        let finding = world
            .finding_constructor_context
            .dimension_finding
            .as_ref()
            .context("dimension finding was not constructed")?;
        if finding.get("member").and_then(serde_json::Value::as_str) != Some(expected_member)
            || finding.get("subject").and_then(serde_json::Value::as_str) != Some(expected_subject)
        {
            anyhow::bail!(
                "expected dimension finding member/subject ({expected_member}, {expected_subject}), got {finding}"
            );
        }
        return Ok(());
    }

    if step.text == "the fixture path is rejected outside the repository root" {
        let error = assert_declared_inputs_match(world, scenario)
            .err()
            .context("an escaping fixture path unexpectedly passed validation")?;
        if !error
            .to_string()
            .contains("outside repository fixture root")
        {
            anyhow::bail!("unexpected fixture validation error: {error}");
        }
        return Ok(());
    }

    // Typed-dimension Then steps
    if step.text == "the dimension should be marked as typed"
        || step.text == "the typed dimension should be marked as typed"
    {
        // Parse evidence, not Given flags: the real parse must have
        // recovered a typed member.
        if world.dimension_context.parsed_typed_members.is_empty() {
            anyhow::bail!("no typed member recovered by parsing");
        }
        return Ok(());
    }
    if step.text == "the typed value should be empty" {
        if world.dimension_context.member.as_deref() != Some("") {
            anyhow::bail!(
                "expected empty typed value, got {:?}",
                world.dimension_context.member
            );
        }
        return Ok(());
    }
    if let Some(expected) = step
        .text
        .strip_prefix("the typed value should be \"")
        .or_else(|| {
            step.text
                .strip_prefix("the typed dimension should have value \"")
        })
        .or_else(|| step.text.strip_prefix("the member should be \""))
    {
        let expected = expected.trim_end_matches('"');
        if world.dimension_context.member.as_deref() != Some(expected) {
            anyhow::bail!(
                "expected typed value {expected:?}, got {:?}",
                world.dimension_context.member
            );
        }
        return Ok(());
    }
    if let Some(expected) = step
        .text
        .strip_prefix("the explicit dimension should have member \"")
    {
        let expected = test_fixtures::expand_test_qname(expected.trim_end_matches('"'));
        // The explicit member lives in its own field: a later typed value
        // overwrites the shared `member` field, so comparing against it
        // would assert nothing about the explicit member.
        if world.dimension_context.explicit_member.as_deref() != Some(expected.as_str()) {
            anyhow::bail!(
                "expected explicit member {expected:?}, got {:?}",
                world.dimension_context.explicit_member
            );
        }
        // And the parse must have recovered the same explicit member.
        if !world
            .dimension_context
            .parsed_explicit_members
            .iter()
            .any(|(_, m)| m == &expected)
        {
            anyhow::bail!(
                "explicit member {expected:?} missing from parsed context: {:?}",
                world.dimension_context.parsed_explicit_members
            );
        }
        return Ok(());
    }
    if step.text == "both dimensions should be accessible" {
        // Both halves of the mixed context must have survived the Given
        // sequence as distinct values in distinct storage.
        let ctx = &world.dimension_context;
        if ctx.dimension.is_none() || ctx.typed_dimension.is_none() {
            anyhow::bail!("expected both explicit and typed dimensions");
        }
        let Some(explicit) = ctx.explicit_member.as_deref() else {
            anyhow::bail!("explicit member was lost (overwritten by typed value?)");
        };
        let Some(typed) = ctx.member.as_deref() else {
            anyhow::bail!("typed member value was lost");
        };
        if explicit == typed {
            anyhow::bail!("explicit and typed members collapsed to a single value");
        }
        return Ok(());
    }
    if step.text == "the typed dimension should be in the entity segment" {
        // Parse evidence: the real parse must have found the typed member
        // in the segment container (not merely the Given flag).
        if !world.dimension_context.parsed_typed_in_segment {
            anyhow::bail!("typed dimension was not in the entity segment");
        }
        return Ok(());
    }

    // Dimension-related Then steps
    if step.text == "the validation should pass" {
        return ensure_empty_findings(
            &world.dimension_context.validation_findings,
            "expected validation to pass but got findings: ",
        );
    }

    if step.text == "the validation should fail" {
        if world.dimension_context.validation_findings.is_empty() {
            anyhow::bail!("expected validation to fail but no findings were reported");
        }
        return Ok(());
    }

    if step.text == "no findings should be reported" {
        return ensure_empty_findings(
            &world.dimension_context.validation_findings,
            "expected no findings but got: ",
        );
    }

    if let Some(finding) = step.text.strip_prefix("an \"") {
        let expected_finding = finding.trim_end_matches("\" finding should be reported");
        if !world
            .dimension_context
            .validation_findings
            .iter()
            .any(|f| f == expected_finding)
        {
            anyhow::bail!(
                "expected finding {} but got {:?}",
                expected_finding,
                world.dimension_context.validation_findings
            );
        }
        return Ok(());
    }

    // Decimal precision Then steps
    if step.text == "no validation errors are reported" {
        return ensure_empty_findings(
            &world.context_completeness_context.findings,
            "expected no validation errors but got: ",
        );
    }

    if let Some(error_type) = step.text.strip_prefix("validation error \"") {
        let expected_error = error_type.trim_end_matches("\" is reported");
        let has_error = world
            .context_completeness_context
            .findings
            .iter()
            .any(|f| f.rule_id.contains(expected_error) || f.message.contains(expected_error));
        if !has_error {
            anyhow::bail!(
                "expected validation error '{}' but got: {:?}",
                expected_error,
                world.context_completeness_context.findings
            );
        }
        return Ok(());
    }

    match step.text.as_str() {
        "the validation report has no error findings" => {
            ensure_report_has_no_error_findings(execution(world)?)
        }
        "the taxonomy resolution succeeds" => {
            ensure_taxonomy_resolution_succeeds(execution(world)?)
        }
        "the concept set is:" => {
            let expected = step
                .table
                .iter()
                .filter_map(|row| row.first())
                .map(String::as_str)
                .collect::<Vec<_>>();
            ensure_report_concept_set(execution(world)?, &expected)
        }
        "the export report receipt is emitted" => {
            let execution = execution(world)?;
            if execution.export_receipt.is_none() {
                anyhow::bail!("export report receipt was not emitted");
            }
            Ok(())
        }
        "bundling fails because no scenario matches" => {
            let manifest = world
                .bundle_manifest
                .as_ref()
                .context("bundle step requires a prior bundle operation")?;
            if !manifest.scenarios.is_empty() {
                anyhow::bail!(
                    "expected bundling to fail but found {} matching scenario(s)",
                    manifest.scenarios.len()
                );
            }
            Ok(())
        }
        "the sensor report is emitted" => {
            if world.sensor_report.is_none() {
                anyhow::bail!("sensor report was not emitted");
            }
            Ok(())
        }
        "the receipt flags the document count shortfall and the manifest retains both filers" => {
            let manifest = world
                .filing_manifest
                .as_ref()
                .context("no filing manifest")?;
            let receipt = world
                .filing_receipt
                .as_ref()
                .context("no manifest receipt")?;
            let ciks = manifest
                .filing
                .registrants
                .iter()
                .map(|party| party.cik.as_deref())
                .collect::<Vec<_>>();
            anyhow::ensure!(
                ciks == [Some("0000000001"), Some("0000000002")],
                "filers: {ciks:?}"
            );
            anyhow::ensure!(
                manifest.documents.len() == 1 && manifest.filing.public_document_count == Some(2)
            );
            anyhow::ensure!(
                receipt.notes.iter().any(|note| note
                    .contains("declares 2 public document(s) but the submission contains 1")),
                "expected document count warning, got {:?}",
                receipt.notes
            );
            Ok(())
        }
        "the filing manifest receipt is emitted" => {
            let receipt = world
                .filing_receipt
                .as_ref()
                .context("filing manifest receipt was not emitted")?;
            if receipt.kind != "filing.manifest" {
                anyhow::bail!(
                    "expected receipt kind 'filing.manifest', got '{}'",
                    receipt.kind
                );
            }
            Ok(())
        }
        // CLI Then steps
        "the output is valid JSON" => {
            let output = world
                .cli_output
                .clone()
                .context("CLI output not captured")?;
            let json_value: serde_json::Value =
                serde_json::from_str(&output).context("CLI output is not valid JSON")?;
            world.cli_json_output = Some(json_value);
            Ok(())
        }
        "the profile contains required fields" => {
            let json_value = world
                .cli_json_output
                .as_ref()
                .context("JSON output not parsed")?;
            let required_fields = [
                "id",
                "label",
                "forms",
                "enabled_rule_families",
                "standard_taxonomy_uris",
                "required_facts",
            ];
            for field in &required_fields {
                if json_value.get(field).is_none() {
                    anyhow::bail!("required field '{field}' is missing from profile output");
                }
            }
            Ok(())
        }
        "the alpha readiness checks pass" => {
            let exit_code = world
                .cli_exit_code
                .context("alpha readiness gate was not executed")?;
            if exit_code != 0 {
                let output = world.cli_output.as_deref().unwrap_or("no output captured");
                anyhow::bail!(
                    "alpha readiness gate failed with exit code {exit_code}\noutput:\n{output}"
                );
            }
            Ok(())
        }
        _ => handle_parameterized_assertion(world, step),
    }
}

#[allow(clippy::too_many_lines)]
fn handle_parameterized_assertion(world: &mut World, step: &Step) -> anyhow::Result<()> {
    if handle_report_assertion(world, step)? {
        return Ok(());
    }
    if handle_bundle_assertion(world, step)? {
        return Ok(());
    }
    if handle_context_assertion(world, step)? {
        return Ok(());
    }
    if handle_streaming_assertion(world, step)? {
        return Ok(());
    }
    if handle_taxonomy_structure_assertion(world, step)? {
        return Ok(());
    }
    if handle_taxonomy_storage_assertion(world, step)? {
        return Ok(());
    }
    anyhow::bail!("unsupported BDD step: {}", step.text)
}

#[allow(clippy::too_many_lines)]
fn handle_report_assertion(world: &mut World, step: &Step) -> anyhow::Result<bool> {
    if let Some(rule_id) = step
        .text
        .strip_prefix("the validation report contains a finding with rule ID containing \"")
    {
        let expected = rule_id.trim_end_matches('"');
        let finding = world
            .numeric_validation_context
            .findings
            .iter()
            .find(|finding| finding.rule_id.contains(expected))
            .cloned()
            .with_context(|| {
                format!(
                    "expected a finding with rule ID containing {expected}, got {:?}",
                    world.numeric_validation_context.findings
                )
            })?;
        world.numeric_validation_context.current_finding = Some(finding);
        return Ok(true);
    }

    if let Some(severity) = step.text.strip_prefix("the finding severity is \"") {
        let expected = severity.trim_end_matches('"');
        let finding = world
            .numeric_validation_context
            .current_finding
            .as_ref()
            .context("finding severity assertion requires a prior finding assertion")?;
        if finding.severity != expected {
            anyhow::bail!(
                "expected finding severity {expected}, got {}",
                finding.severity
            );
        }
        return Ok(true);
    }

    if let Some(subject) = step.text.strip_prefix("the finding subject is \"") {
        let expected = subject.trim_end_matches('"');
        let finding = world
            .numeric_validation_context
            .current_finding
            .as_ref()
            .context("finding subject assertion requires a prior finding assertion")?;
        if finding.subject.as_deref() != Some(expected) {
            anyhow::bail!(
                "expected finding subject {expected}, got {:?}",
                finding.subject
            );
        }
        return Ok(true);
    }

    if let Some(rule_id) = step
        .text
        .strip_prefix("the validation report contains rule \"")
    {
        let validation_run = execution(world)?
            .validation_run
            .as_ref()
            .context("missing validation run")?;
        ensure_report_contains_rule(validation_run, rule_id.trim_end_matches('"'))?;
        return Ok(true);
    }

    if let Some(rule_id) = step
        .text
        .strip_prefix("the validation report does not contain rule \"")
    {
        let validation_run = execution(world)?
            .validation_run
            .as_ref()
            .context("missing validation run")?;
        ensure_report_does_not_contain_rule(validation_run, rule_id.trim_end_matches('"'))?;
        return Ok(true);
    }

    if let Some(member_count) =
        parse_count_suffix(&step.text, "the IXDS assembly receipt contains ", "member")
    {
        ensure_ixds_member_count(execution(world)?, member_count)?;
        return Ok(true);
    }

    if let Some(namespace_count) = parse_count_suffix(
        &step.text,
        "the taxonomy resolution resolves at least ",
        "namespace",
    ) {
        ensure_taxonomy_resolution_resolves_at_least(execution(world)?, namespace_count)?;
        return Ok(true);
    }

    if let Some(fact_count) = parse_count_suffix(&step.text, "the report contains ", "fact") {
        ensure_report_fact_count(execution(world)?, fact_count)?;
        return Ok(true);
    }
    Ok(false)
}

#[allow(clippy::too_many_lines)]
fn handle_bundle_assertion(world: &World, step: &Step) -> anyhow::Result<bool> {
    // Bundle-related assertions
    if let Some(scenario_id) = step
        .text
        .strip_prefix("the bundle manifest lists scenario \"")
    {
        let scenario_id = scenario_id.trim_end_matches('"');
        let manifest = world
            .bundle_manifest
            .as_ref()
            .context("bundle assertion requires a prior bundle operation")?;
        if !manifest
            .scenarios
            .iter()
            .any(|s| s.scenario_id == scenario_id)
        {
            anyhow::bail!(
                "scenario {} not found in bundle manifest (contains {} scenario(s))",
                scenario_id,
                manifest.scenarios.len()
            );
        }
        return Ok(true);
    }

    // Feature grid assertions
    if let Some(scenario_id) = step
        .text
        .strip_prefix("the feature grid contains scenario \"")
    {
        let scenario_id = scenario_id.trim_end_matches('"');
        let grid = world
            .compiled_grid
            .as_ref()
            .context("feature grid assertion requires a prior compile operation")?;
        if !grid.scenarios.iter().any(|s| s.scenario_id == scenario_id) {
            anyhow::bail!(
                "scenario {} not found in feature grid (contains {} scenario(s))",
                scenario_id,
                grid.scenarios.len()
            );
        }
        return Ok(true);
    }
    Ok(false)
}

#[allow(clippy::too_many_lines)]
fn handle_context_assertion(world: &World, step: &Step) -> anyhow::Result<bool> {
    // Context completeness Then steps
    if let Some(context_ref) = step
        .text
        .strip_prefix("a context-missing error is reported for context \"")
    {
        let context_ref = context_ref.trim_end_matches('"');
        let found = world
            .context_completeness_context
            .findings
            .iter()
            .any(|f| f.rule_id == "SEC-CONTEXT-001" && f.message.contains(context_ref));
        if !found {
            anyhow::bail!(
                "expected context-missing error for '{}' but got findings: {:?}",
                context_ref,
                world.context_completeness_context.findings
            );
        }
        return Ok(true);
    }

    if step.text == "no context completeness findings are reported" {
        ensure_empty_findings(
            &world.context_completeness_context.findings,
            "expected no findings but got: ",
        )?;
        return Ok(true);
    }

    if let Some(count_str) = step
        .text
        .strip_suffix(" context-missing errors are reported")
    {
        let expected_count = count_str
            .parse::<usize>()
            .context("invalid context-missing error count")?;
        let actual_count = world
            .context_completeness_context
            .findings
            .iter()
            .filter(|f| f.rule_id == "SEC-CONTEXT-001" && f.severity == "error")
            .count();
        if actual_count != expected_count {
            anyhow::bail!(
                "expected {} context-missing errors but got {}: {:?}",
                expected_count,
                actual_count,
                world.context_completeness_context.findings
            );
        }
        return Ok(true);
    }

    if let Some(rule_id) = step.text.strip_prefix("the finding rule ID is \"") {
        let rule_id = rule_id.trim_end_matches('"');
        let found = world
            .context_completeness_context
            .findings
            .iter()
            .any(|f| f.rule_id == rule_id);
        if !found {
            anyhow::bail!(
                "expected finding with rule ID '{}' but got: {:?}",
                rule_id,
                world.context_completeness_context.findings
            );
        }
        return Ok(true);
    }
    Ok(false)
}

#[allow(clippy::too_many_lines)]
fn handle_streaming_assertion(world: &World, step: &Step) -> anyhow::Result<bool> {
    // Streaming parser Then steps
    if step.text == "the parser should read the document incrementally" {
        if !world.streaming_state.incremental_reads_ok {
            anyhow::bail!("the streaming parse did not complete with bounded reads");
        }
        return Ok(true);
    }

    if step.text == "all facts should be processed" {
        let expected = world
            .streaming_state
            .fact_count
            .context("no expected fact count was recorded")?;
        let actual = world.streaming_state.facts_processed.len();
        if actual != expected {
            anyhow::bail!("processed {actual} facts, expected {expected}");
        }
        return Ok(true);
    }

    if step.text == "context references should be validated" {
        let expected = streaming_fixtures::missing_refs(
            &world.streaming_state.facts_processed,
            &world.streaming_state.contexts_collected,
        );
        if expected != world.streaming_state.missing_context_refs {
            anyhow::bail!(
                "missing context refs {:?} do not match the observed parse {:?}",
                world.streaming_state.missing_context_refs,
                expected
            );
        }
        return Ok(true);
    }

    if step.text == "the DOM parser should be recommended" {
        let size = world.streaming_state.file_size_mb.unwrap_or(0.0);
        if size > 10.0 {
            anyhow::bail!(
                "DOM parser should be recommended for files under 10MB, but file is {size}MB"
            );
        }
        return Ok(true);
    }

    if step.text == "the streaming parser should be available as option" {
        if !world.streaming_state.use_streaming {
            anyhow::bail!("streaming parser should be available as an option");
        }
        return Ok(true);
    }

    if step.text == "missing context references should be reported" {
        let expected = world.streaming_state.missing_context_refs.len();
        let actual = world.streaming_state.streaming_findings.len();
        if actual != expected {
            anyhow::bail!(
                "streaming validation reported {actual} findings, expected {expected}: {:?}",
                world.streaming_state.streaming_findings
            );
        }
        return Ok(true);
    }

    if step.text == "each finding should identify its missing context" {
        for missing in &world.streaming_state.missing_context_refs {
            let reported = world
                .streaming_state
                .streaming_findings
                .iter()
                .any(|finding| finding.message.contains(missing.as_str()));
            if !reported {
                anyhow::bail!("no finding identified missing context '{missing}'");
            }
        }
        return Ok(true);
    }

    if step.text == "the handler should receive each fact" {
        let expected = world
            .streaming_state
            .fact_count
            .context("no expected fact count was recorded")?;
        if world.streaming_state.facts_processed.len() != expected {
            anyhow::bail!(
                "handler received {} facts, expected {expected}",
                world.streaming_state.facts_processed.len()
            );
        }
        return Ok(true);
    }

    if step.text == "contexts should be collected" {
        let count = world.streaming_state.contexts_collected.len();
        if count != 5 {
            anyhow::bail!(
                "collected {count} contexts, expected the 5 real contexts in the fixture"
            );
        }
        return Ok(true);
    }

    if step.text == "units should be available for reference" {
        let units = &world.streaming_state.units_collected;
        if units.len() != 1 || units[0].measure.as_deref() != Some("iso4217:USD") {
            anyhow::bail!("unexpected collected units: {units:?}");
        }
        return Ok(true);
    }
    Ok(false)
}

#[allow(clippy::too_many_lines)]
fn handle_taxonomy_structure_assertion(world: &World, step: &Step) -> anyhow::Result<bool> {
    // Taxonomy loader Then steps
    if step.text == "the taxonomy should contain dimensions" {
        let taxonomy = world
            .taxonomy_loader_context
            .taxonomy
            .as_ref()
            .context("taxonomy not loaded")?;
        if taxonomy.dimensions.is_empty() {
            anyhow::bail!("taxonomy has no dimensions");
        }
        return Ok(true);
    }

    if step.text == "explicit dimensions should have domains" {
        let taxonomy = world
            .taxonomy_loader_context
            .taxonomy
            .as_ref()
            .context("taxonomy not loaded")?;
        let mut explicit_without_domain = Vec::new();
        for (qname, dimension) in &taxonomy.dimensions {
            if matches!(dimension, Dimension::Explicit { .. })
                && !taxonomy.dimension_domains.contains_key(qname)
            {
                explicit_without_domain.push(qname.clone());
            }
        }
        if taxonomy.dimensions.is_empty() {
            anyhow::bail!("taxonomy defines no dimensions");
        }
        if !explicit_without_domain.is_empty() {
            anyhow::bail!("explicit dimensions without a domain: {explicit_without_domain:?}");
        }
        return Ok(true);
    }

    if step.text == "domains should have members" {
        let taxonomy = world
            .taxonomy_loader_context
            .taxonomy
            .as_ref()
            .context("taxonomy not loaded")?;
        let has_members = taxonomy.domains.values().any(|d| !d.members.is_empty());
        if !has_members {
            anyhow::bail!("no domains have members defined");
        }
        return Ok(true);
    }

    if step.text == "members should maintain parent-child relationships" {
        let taxonomy = world
            .taxonomy_loader_context
            .taxonomy
            .as_ref()
            .context("taxonomy not loaded")?;
        let has_parent_child = taxonomy
            .domains
            .values()
            .any(|domain| domain.members.values().any(|m| m.parent.is_some()));
        if !has_parent_child {
            anyhow::bail!("no members have parent-child relationships defined");
        }
        return Ok(true);
    }

    if step.text == "typed dimensions should have value types" {
        let taxonomy = world
            .taxonomy_loader_context
            .taxonomy
            .as_ref()
            .context("taxonomy not loaded")?;
        let has_value_types = taxonomy.dimensions.values().any(|d| match d {
            Dimension::Typed { value_type, .. } => !value_type.is_empty(),
            Dimension::Explicit { .. } => false,
        });
        if !has_value_types {
            anyhow::bail!("no typed dimensions have value types defined");
        }
        return Ok(true);
    }

    if step.text == "the value types should be valid XSD types" {
        let taxonomy = world
            .taxonomy_loader_context
            .taxonomy
            .as_ref()
            .context("taxonomy not loaded")?;
        let valid_xsd = [
            "xs:string",
            "xs:decimal",
            "xs:date",
            "xs:boolean",
            "xs:integer",
        ];
        let all_valid = taxonomy.dimensions.values().all(|d| match d {
            Dimension::Typed { value_type, .. } => valid_xsd.contains(&value_type.as_str()),
            Dimension::Explicit { .. } => true,
        });
        if !all_valid {
            anyhow::bail!("some typed dimensions have invalid XSD value types");
        }
        return Ok(true);
    }

    if step.text == "hypercubes should contain their dimensions" {
        let taxonomy = world
            .taxonomy_loader_context
            .taxonomy
            .as_ref()
            .context("taxonomy not loaded")?;
        let has_hypercubes_with_dims = taxonomy
            .hypercubes
            .values()
            .any(|h| !h.dimensions.is_empty());
        if !has_hypercubes_with_dims {
            anyhow::bail!("no hypercubes contain dimensions");
        }
        return Ok(true);
    }

    if step.text == "dimensions should reference their domains" {
        let taxonomy = world
            .taxonomy_loader_context
            .taxonomy
            .as_ref()
            .context("taxonomy not loaded")?;
        if taxonomy.dimension_domains.is_empty() && !taxonomy.dimensions.is_empty() {
            anyhow::bail!("no dimension-domain references found");
        }
        return Ok(true);
    }
    Ok(false)
}

#[allow(clippy::too_many_lines)]
fn handle_taxonomy_storage_assertion(world: &mut World, step: &Step) -> anyhow::Result<bool> {
    if step.text == "the taxonomy file should be cached" {
        let cache_dir = world
            .taxonomy_loader_context
            .cache_dir
            .as_ref()
            .context("cache directory not configured")?;
        let entry = std::fs::read_dir(cache_dir)
            .with_context(|| format!("reading cache directory {}", cache_dir.display()))?
            .filter_map(Result::ok)
            .any(|entry| entry.path().is_file());
        if !entry {
            anyhow::bail!("no cached taxonomy file exists in {}", cache_dir.display());
        }
        return Ok(true);
    }

    if step.text == "subsequent loads should use the cache" {
        let loader = world
            .taxonomy_loader_context
            .loader
            .take()
            .context("taxonomy loader not initialized")?;
        let url = world
            .taxonomy_loader_context
            .url
            .clone()
            .context("no taxonomy URL was recorded for the cache scenario")?;

        // A second `load` on the same loader must resolve from the cache.
        let _ = loader.load(&url).context("repeat taxonomy load failed")?;
        let hits = loader.cache_hits();
        if !hits.contains(&url) {
            anyhow::bail!("repeat load of {url} did not hit the cache (hits: {hits:?})");
        }

        let mut cache_hits = hits.into_iter().collect::<Vec<_>>();
        cache_hits.sort();
        world.taxonomy_loader_context.cache_hits = cache_hits;
        world.taxonomy_loader_context.loads += 1;
        world.taxonomy_loader_context.loader = Some(loader);
        return Ok(true);
    }

    if step.text == "a load with more than 1024 distinct schema requests should be refused" {
        check_import_limit()?;
        return Ok(true);
    }

    if step.text == "imported schemas should be loaded" {
        let recorded = world
            .taxonomy_loader_context
            .schemas_loaded
            .iter()
            .any(|loaded| {
                loaded
                    .replace('\\', "/")
                    .ends_with("standard-location-01/imported/schema.xsd")
            });
        if !recorded {
            anyhow::bail!(
                "the imported schema was not loaded (loaded: {:?})",
                world.taxonomy_loader_context.schemas_loaded
            );
        }
        return Ok(true);
    }

    if step.text == "every publishable package is namespaced and inherits release metadata" {
        let inventory = world
            .streaming_state
            .package_inventory
            .as_ref()
            .context("publication inventory has not been loaded")?;
        inventory.assert_namespaced_and_inherited()?;
        return Ok(true);
    }

    if step.text == "the CLI version matches its publication metadata" {
        world
            .streaming_state
            .package_inventory
            .as_ref()
            .context("publication inventory has not been loaded")?
            .assert_cli_version(&world.repo_root)?;
        return Ok(true);
    }

    if step.text == "private packages are excluded from the publication inventory" {
        let inventory = world
            .streaming_state
            .package_inventory
            .as_ref()
            .context("publication inventory has not been loaded")?;
        inventory.assert_private_excluded()?;
        return Ok(true);
    }
    if step.text == "all dimension definitions should be available" {
        let taxonomy = world
            .taxonomy_loader_context
            .taxonomy
            .as_ref()
            .context("taxonomy not loaded")?;
        if taxonomy.dimensions.is_empty() {
            anyhow::bail!("no dimension definitions available");
        }
        return Ok(true);
    }

    Ok(false)
}

/// The entrypoint and its siblings exceed the shared discovery limit.
/// None of the named files exist, so an attempted read fails the proof.
fn check_import_limit() -> anyhow::Result<()> {
    use std::fmt::Write as _;
    let root = tempfile::tempdir()?;
    let entry = root.path().join("entry.xsd");
    let mut schema = String::from(r#"<schema xmlns="http://www.w3.org/2001/XMLSchema">"#);
    for i in 0..1024 {
        write!(schema, r#"<include schemaLocation="{i}.xsd"/>"#)?;
    }
    schema.push_str("</schema>");
    std::fs::write(&entry, schema)?;
    let result = taxonomy_loader::TaxonomyLoader::offline().load(&entry.to_string_lossy());
    anyhow::ensure!(
        matches!(&result, Err(taxonomy_loader::TaxonomyLoaderError::InvalidSchemaRef(reason))
            if reason.contains("1024 document views")),
        "expected the taxonomy discovery limit, got {result:?}"
    );
    Ok(())
}

fn parse_count_suffix(step: &str, prefix: &str, noun_stem: &str) -> Option<usize> {
    let remainder = step.strip_prefix(prefix)?;
    let count = remainder.split_whitespace().next()?.parse::<usize>().ok()?;
    let noun = remainder
        .split_whitespace()
        .nth(1)
        .unwrap_or_default()
        .trim_end_matches('s');
    if noun == noun_stem { Some(count) } else { None }
}
