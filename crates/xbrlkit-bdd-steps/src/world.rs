//! Scenario world state and context types.

use scenario_contract::{BundleManifest, FeatureGrid};
use scenario_runner::ScenarioExecution;
use std::path::PathBuf;
use xbrlkit_taxonomy_types::DimensionTaxonomy;

use crate::package_readiness;

#[derive(Debug, Clone)]
pub struct World {
    pub repo_root: PathBuf,
    pub grid: FeatureGrid,
    pub profile_id: Option<String>,
    pub fixture_dirs: Vec<PathBuf>,
    pub execution: Option<ScenarioExecution>,
    pub dimension_context: DimensionContext,
    pub context_completeness_context: ContextCompletenessContext,
    pub numeric_validation_context: NumericValidationContext,
    pub finding_constructor_context: FindingConstructorContext,
    pub streaming_state: BddWorldState,
    pub taxonomy_loader_context: TaxonomyLoaderContext,
    pub bundle_manifest: Option<BundleManifest>,
    pub validation_receipt: Option<xbrlkit_receipts::Receipt>,
    pub sensor_report: Option<serde_json::Value>,
    pub filing_manifest: Option<xbrlkit_edgar::FilingManifest>,
    pub filing_receipt: Option<xbrlkit_receipts::Receipt>,
    pub compiled_grid: Option<FeatureGrid>,
    pub cli_output: Option<String>,
    pub cli_json_output: Option<serde_json::Value>,
    pub cli_exit_code: Option<i32>,
}

#[derive(Debug, Clone, Default)]
pub struct DimensionContext {
    pub dimension: Option<String>,
    pub member: Option<String>,
    pub concept: Option<String>,
    pub required_dimension: Option<String>,
    pub validation_findings: Vec<String>,
    pub typed_value_type: Option<String>, // Added for typed value validation
    pub typed_dimension: Option<String>,
    pub typed_in_segment: bool,
    /// Explicit member recorded separately from the typed value. The two
    /// previously shared the `member` field, so a typed value overwrote the
    /// explicit member and the mixed-context assertion could not compare it.
    pub explicit_member: Option<String>,
    /// Members recovered by actually parsing the synthesized context XML in
    /// the `I parse the context dimensions` step: (dimension, member).
    pub parsed_explicit_members: Vec<(String, String)>,
    /// Typed members recovered by the real parse: (dimension, value).
    pub parsed_typed_members: Vec<(String, String)>,
    /// Whether the real parse found the typed member in the entity segment.
    pub parsed_typed_in_segment: bool,
}

#[derive(Debug, Clone, Default)]
pub struct ContextCompletenessContext {
    pub contexts: Vec<xbrlkit_contexts::Context>,
    pub facts: Vec<xbrlkit_report_types::Fact>,
    pub findings: Vec<xbrlkit_report_types::ValidationFinding>,
}

#[derive(Debug, Clone, Default)]
pub struct NumericValidationContext {
    pub facts: Vec<xbrlkit_report_types::Fact>,
    pub findings: Vec<xbrlkit_report_types::ValidationFinding>,
    pub current_finding: Option<xbrlkit_report_types::ValidationFinding>,
}

#[derive(Debug, Clone, Default)]
pub struct FindingConstructorContext {
    pub fact: Option<xbrlkit_report_types::Fact>,
    pub dimension: Option<String>,
    pub member: Option<String>,
    pub fact_finding: Option<serde_json::Value>,
    pub dimension_finding: Option<serde_json::Value>,
}

#[derive(Debug, Clone, Default)]
pub struct BddWorldState {
    pub file_size_mb: Option<f64>,
    pub fact_count: Option<usize>,
    pub facts_processed: Vec<xbrlkit_stream::StreamingFact>,
    pub contexts_collected: Vec<xbrlkit_stream::StreamingContext>,
    pub units_collected: Vec<xbrlkit_stream::StreamingUnit>,
    pub use_streaming: bool,
    pub missing_context_refs: Vec<String>,
    /// Every n-th generated fact references an undefined context.
    pub missing_every: Option<usize>,
    /// Whether the streaming parse only made bounded reads.
    pub incremental_reads_ok: bool,
    /// Findings from the real streaming context-completeness path.
    pub streaming_findings: Vec<xbrlkit_report_types::ValidationFinding>,
    /// Publishable package names resolved from Cargo workspace metadata.
    pub publishable_packages: Vec<String>,
    /// Private package names resolved from Cargo workspace metadata.
    pub private_packages: Vec<String>,
    /// Validated publication inventory loaded by the package-readiness Given step.
    pub package_inventory: Option<package_readiness::Inventory>,
}

#[derive(Debug, Clone, Default)]
pub struct TaxonomyLoaderContext {
    pub loader: Option<taxonomy_loader::TaxonomyLoader>,
    pub taxonomy: Option<DimensionTaxonomy>,
    pub cache_dir: Option<PathBuf>,
    pub schema_path: Option<String>,
    pub loaded: bool,
    /// Cache hits observed by the loader for this world.
    pub cache_hits: Vec<String>,
    /// Schemas resolved by the loader (imports included).
    pub schemas_loaded: Vec<String>,
    /// Entrypoint URL, when the scenario loads over a URL.
    pub url: Option<String>,
    /// Generation counter so a re-load is expressed as a new scenario step.
    pub loads: usize,
}

impl World {
    #[must_use]
    pub fn new(repo_root: PathBuf, grid: FeatureGrid) -> Self {
        Self {
            repo_root,
            grid,
            profile_id: None,
            fixture_dirs: Vec::new(),
            execution: None,
            dimension_context: DimensionContext::default(),
            context_completeness_context: ContextCompletenessContext::default(),
            numeric_validation_context: NumericValidationContext::default(),
            finding_constructor_context: FindingConstructorContext::default(),
            streaming_state: BddWorldState::default(),
            taxonomy_loader_context: TaxonomyLoaderContext::default(),
            bundle_manifest: None,
            validation_receipt: None,
            sensor_report: None,
            filing_manifest: None,
            filing_receipt: None,
            compiled_grid: None,
            cli_output: None,
            cli_json_output: None,
            cli_exit_code: None,
        }
    }

    /// Points the taxonomy loader at the shared standard-location fixture.
    /// Used by Given steps that need a schema-bearing taxonomy on disk.
    pub fn load_fixture_schema(&mut self) {
        // Absolute so the fixture resolves regardless of the process CWD.
        self.taxonomy_loader_context.schema_path = Some(
            self.repo_root
                .join("fixtures/synthetic/taxonomy/standard-location-01/schema.xsd")
                .to_string_lossy()
                .to_string(),
        );
        self.taxonomy_loader_context.url = None;
        self.taxonomy_loader_context.loader = Some(taxonomy_loader::TaxonomyLoader::new());
    }
}
