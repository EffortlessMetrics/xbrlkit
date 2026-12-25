//! Facade crate for `XBRLKit` (published as `xbrlkit-rs`).
//!
//! The facade re-exports the types an external consumer needs to build a real
//! workflow: report/fact/finding models, receipts, profiles, contexts and the
//! taxonomy dimension/DTS types, plus the validation pipeline and the
//! export/projection/comparison operations.

mod diff;
mod edgar;
mod export;
mod oim;
mod submission;

pub use diff::diff_reports;
pub use edgar::{
    Attachment, Document, FilingIdentity, FilingLoadError, FilingManifest, Registrant,
    load_from_submission, strip_xbrl_transport_wrapper,
};
pub use export::{export_json, export_json_to};
pub use oim::to_json_value;
pub use submission::{SubmissionAssembly, assemble_submission};

pub use xbrlkit_contexts::{
    Context, ContextDiagnostic, ContextDiagnosticKind, ContextParse, ContextSet, DimensionMember,
    DimensionalContainer, EntityIdentifier, Period,
};
pub use xbrlkit_inline::{
    InlineDocument, InlineFact, InlineParseError, InlineUsage, InlineUsageKind, Unit, UnitSet,
    normalize_numeric, parse_inline_document,
};
pub use xbrlkit_profiles::*;
pub use xbrlkit_receipts::*;
pub use xbrlkit_report_types::*;
pub use xbrlkit_taxonomy_types::{
    Dimension, DimensionTaxonomy, Domain, DomainMember, DtsDescriptor, Hypercube, NamespaceMapping,
};
pub use xbrlkit_validation::validate_filing;
pub use xbrlkit_validation::*;
