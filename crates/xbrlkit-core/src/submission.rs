//! Submission-to-report assembly for the integrated filing path.

use crate::edgar::{Document, FilingLoadError, FilingManifest, load_from_submission};
use xbrlkit_inline::{InlineDocument, InlineParseError, parse_inline_document};
use xbrlkit_report_types::CanonicalReport;

/// A submission with its primary inline member extracted.
#[derive(Debug, Clone)]
pub struct SubmissionAssembly {
    pub manifest: FilingManifest,
    pub inline: InlineDocument,
    /// The primary member source.
    pub source: String,
}

impl SubmissionAssembly {
    /// Canonical report carrying the extracted facts, the parse diagnostics and
    /// any [`FilingManifest::document_count_warning`].
    #[must_use]
    pub fn report(&self) -> CanonicalReport {
        let mut report = self.inline.to_report();
        report
            .findings
            .extend(self.manifest.document_count_warning());
        report
    }

    /// File name of the primary inline member.
    #[must_use]
    pub fn primary_member(&self) -> &str {
        &self.inline.member
    }

    /// Taxonomy entry points declared by the primary member.
    #[must_use]
    pub fn schema_refs(&self) -> &[String] {
        &self.inline.schema_refs
    }

    /// Documents whose contents the taxonomy resolver may need on disk.
    pub fn taxonomy_documents(&self) -> impl Iterator<Item = &Document> {
        self.manifest.documents.iter().filter(|document| {
            let extension = document
                .filename
                .rsplit_once('.')
                .map(|(_, extension)| extension.to_ascii_lowercase());
            document.text.is_some() && matches!(extension.as_deref(), Some("xsd" | "xml" | "xbrl"))
        })
    }
}

/// Loads a filing submission and extracts its primary inline member.
///
/// # Errors
/// Returns [`FilingLoadError`] when the input is not a complete submission,
/// when no primary document is present, or when the primary document is not
/// well-formed inline XBRL.
pub fn assemble_submission(input: &str) -> Result<SubmissionAssembly, FilingLoadError> {
    let (manifest, _) = load_from_submission(input)?;
    let (primary_filename, source) = {
        let primary = manifest.primary().ok_or_else(|| {
            FilingLoadError::Unsupported("submission has no primary document".to_string())
        })?;
        let text = primary.content().ok_or_else(|| {
            FilingLoadError::Unsupported(format!(
                "primary document '{}' has no <TEXT> payload",
                primary.filename
            ))
        })?;
        (primary.filename.clone(), text.to_string())
    };
    let inline =
        parse_inline_document(&source, &primary_filename).map_err(|error| match error {
            InlineParseError::Xml(message) => FilingLoadError::Malformed(format!(
                "primary document '{primary_filename}': {message}"
            )),
            InlineParseError::Empty => FilingLoadError::Unsupported(format!(
                "primary document '{primary_filename}' is empty"
            )),
        })?;
    Ok(SubmissionAssembly {
        manifest,
        inline,
        source,
    })
}
