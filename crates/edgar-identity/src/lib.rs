//! EDGAR scaffolding: filing identity, SGML headers and attachment inventory.

mod attachments;
mod identity;
mod sgml;

pub use attachments::Attachment;
pub use identity::{
    Document, FilingIdentity, FilingLoadError, FilingManifest, load_from_submission,
    parse_documents, parse_identity,
};
pub use sgml::parse_identity as parse_identity_lenient;
