//! EDGAR scaffolding: filing identity, SGML header parsing, attachment
//! inventory and the filing-load use case.
//!
//! Kept private: identity fields are synthetic defaults and loading
//! synthesizes an attachment, so this does not claim real filing ingestion.

mod attachments;
mod filing;
mod identity;
mod sgml;

pub use attachments::{Attachment, FilingManifest, build_manifest};
pub use filing::load_from_submission;
pub use identity::FilingIdentity;
pub use sgml::parse_identity;
