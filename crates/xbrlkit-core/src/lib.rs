//! Facade crate for `XBRLKit` (published as `xbrlkit-rs`).
//!
//! This crate alone is enough to validate a filing: it re-exports the
//! report/fact/finding models, receipts, profiles, contexts, inline extraction,
//! the taxonomy types and loader, and the validation pipeline, and adds
//! submission loading and the export and comparison operations.
//!
//! # Validating a submission
//!
//! ```no_run
//! use xbrlkit_rs::{
//!     FilingRunInput, TaxonomyLoader, assemble_submission, load_packaged_profile, validate_filing,
//! };
//!
//! # fn main() -> Result<(), Box<dyn std::error::Error>> {
//! let assembly = assemble_submission(&std::fs::read_to_string("submission.txt")?)?;
//! let profile = load_packaged_profile("sec/efm-77/opco")?;
//!
//! // The filer's own schema and linkbases, `assembly.taxonomy_documents()`,
//! // must already be in this directory, next to each other. The entry point is
//! // the schema named by `assembly.schema_refs()`.
//! let taxonomy =
//!     TaxonomyLoader::offline_with_cache_dir("taxonomy-cache").load("staged/example.xsd")?;
//!
//! let report = assembly.report();
//! let header = assembly.manifest.filing.header();
//! let run = validate_filing(
//!     &FilingRunInput::new(
//!         &report,
//!         &assembly.inline.contexts,
//!         &assembly.inline.units,
//!         &taxonomy,
//!         &profile,
//!         &[&assembly.inline],
//!     )
//!     .with_header(&header),
//! );
//! println!("{:?}: {} findings", run.receipt.result, run.report.findings.len());
//! # Ok(())
//! # }
//! ```
//!
//! Three inputs decide what is checked:
//!
//! - **Profile.** [`load_packaged_profile`] returns the SEC operating-company
//!   pack that ships with the library. [`ProfilePack::default`] has no rules,
//!   so it is not a substitute: nothing is checked against it.
//! - **Taxonomy.** The library does not write the filer's schema files to disk
//!   for you. Their names come from the submission: reject any that is not a
//!   plain file name before you use it in a path. An empty
//!   [`DimensionTaxonomy`] gives the dimensional checks nothing to check, so
//!   treat a load failure as an error of the run.
//! - **Taxonomy cache.** Schemas the filer references, such as US GAAP, are not
//!   packaged. [`TaxonomyLoader::offline_with_cache_dir`] reads them from a
//!   directory; the `http` feature, off by default, allows
//!   [`TaxonomyLoader::with_cache_dir`] to download them into it.

mod diff;
mod edgar;
mod export;
mod submission;

pub use diff::diff_reports;
pub use edgar::{
    Attachment, Document, FilingIdentity, FilingLoadError, FilingManifest, Registrant,
    load_from_submission, strip_xbrl_transport_wrapper,
};
pub use export::{export_json, export_json_to, to_json_value};
pub use submission::{SubmissionAssembly, assemble_submission};

pub use taxonomy_loader::{TaxonomyLoader, TaxonomyLoaderError};
pub use xbrlkit_contexts::{
    Context, ContextDiagnostic, ContextDiagnosticKind, ContextError, ContextParse, ContextSet,
    DimensionMember, DimensionalContainer, EntityIdentifier, Period, get_dimensional_members,
    parse_contexts, parse_contexts_with_diagnostics,
};
pub use xbrlkit_inline::{
    InlineDocument, InlineFact, InlineParseError, InlineUsage, InlineUsageKind, NumericError,
    TransformError, Unit, UnitSet, normalize_numeric, parse_inline_document, transform_by_name,
    transform_non_numeric,
};
pub use xbrlkit_profiles::*;
pub use xbrlkit_receipts::*;
pub use xbrlkit_report_types::*;
pub use xbrlkit_taxonomy_types::{
    Dimension, DimensionTaxonomy, Domain, DomainMember, DtsDescriptor, Hypercube, NamespaceMapping,
};
pub use xbrlkit_validation::validate_filing;
pub use xbrlkit_validation::*;
