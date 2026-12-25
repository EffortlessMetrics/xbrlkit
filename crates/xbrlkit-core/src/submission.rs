//! Submission-to-report assembly for the integrated filing path.

use crate::edgar::{Document, FilingLoadError, FilingManifest, load_from_submission};
use xbrlkit_inline::{InlineDocument, InlineParseError, InlineUsageKind, parse_inline_document};
use xbrlkit_report_types::{CanonicalReport, ValidationFinding};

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

/// Namespaces of the inline XBRL versions that [`parse_inline_document`] reads.
const INLINE_NAMESPACES: [&str; 2] = [
    "http://www.xbrl.org/2013/inlineXBRL",
    "http://www.xbrl.org/2008/inlineXBRL",
];

/// Look for an element in the inline vocabulary even in ordinary HTML with
/// unclosed tags. Resolve names in scope and ignore comments and CDATA.
/// Namespace values can use character references.
fn has_inline_start_tag(source: &str) -> bool {
    use quick_xml::{NsReader, events::Event, name::ResolveResult};

    let mut reader = NsReader::from_str(source);
    reader.config_mut().check_end_names = false;
    reader.config_mut().allow_unmatched_ends = true;
    while let Ok((namespace, event)) = reader.read_resolved_event() {
        if matches!(event, Event::Eof) {
            break;
        }
        if matches!(event, Event::Start(_) | Event::Empty(_))
            && let ResolveResult::Bound(ns) = namespace
            && let Ok(raw) = std::str::from_utf8(ns.as_ref())
            && let Ok(uri) = quick_xml::escape::unescape(raw)
            && INLINE_NAMESPACES.contains(&uri.as_ref())
        {
            return true;
        }
    }
    false
}

fn has_inline_markup(inline: &InlineDocument) -> bool {
    inline
        .usages
        .iter()
        .any(|usage| usage.kind == InlineUsageKind::Element)
}

/// Whether an HTML document other than the primary one is inline XBRL.
///
/// One that has an inline start tag but cannot be parsed counts, so it is
/// reported rather than ignored.
fn is_inline_member(document: &Document) -> bool {
    let is_html = document
        .filename
        .rsplit_once('.')
        .is_some_and(|(_, extension)| {
            ["htm", "html", "xhtml"]
                .iter()
                .any(|html| extension.eq_ignore_ascii_case(html))
        });
    is_html && document.content().is_some_and(has_inline_start_tag)
}

/// `'a.htm' (EX-13), 'b.htm' (EX-99.1)`.
fn describe(documents: &[&Document]) -> String {
    documents
        .iter()
        .map(|document| format!("'{}' ({})", document.filename, document.kind))
        .collect::<Vec<_>>()
        .join(", ")
}

/// Loads a filing submission and extracts its primary inline member.
///
/// Only the primary document is extracted. EDGAR validates the inline XBRL
/// documents of a submission together, with contexts and units shared between
/// them, so a submission with inline XBRL in any other document is refused
/// rather than judged on part of its data. The filing fee exhibit is the
/// exception: EDGAR validates it on its own, so it only adds an
/// `XBRL.INLINE.MEMBER_NOT_VALIDATED` warning.
///
/// # Errors
/// Returns [`FilingLoadError::Unsupported`] when the submission has no inline
/// XBRL or has it outside the primary document, and other [`FilingLoadError`]s
/// when the input is not a complete submission, when no primary document is
/// present, or when the primary document is not well-formed inline XBRL.
pub fn assemble_submission(input: &str) -> Result<SubmissionAssembly, FilingLoadError> {
    let (manifest, _) = load_from_submission(input)?;
    let primary = manifest.primary().ok_or_else(|| {
        FilingLoadError::Unsupported("submission has no primary document".to_string())
    })?;
    let filename = &primary.filename;
    let source = primary.content().ok_or_else(|| {
        FilingLoadError::Unsupported(format!(
            "primary document '{filename}' has no <TEXT> payload"
        ))
    })?;
    let inline = match parse_inline_document(source, filename) {
        Ok(inline) => has_inline_markup(&inline).then_some(inline),
        // Ordinary HTML and plain text need not be well-formed XML.
        Err(InlineParseError::Xml(_)) if !has_inline_start_tag(source) => None,
        Err(InlineParseError::Xml(message)) => {
            return Err(FilingLoadError::Malformed(format!(
                "primary document '{filename}': {message}"
            )));
        }
        Err(InlineParseError::Empty) => {
            return Err(FilingLoadError::Unsupported(format!(
                "primary document '{filename}' is empty"
            )));
        }
    };
    let others: Vec<&Document> = manifest
        .documents
        .iter()
        .filter(|document| !document.is_primary && is_inline_member(document))
        .collect();
    let Some(mut inline) = inline else {
        return Err(FilingLoadError::Unsupported(if others.is_empty() {
            "the submission contains no inline XBRL".to_string()
        } else {
            format!(
                "primary document '{filename}' has no inline XBRL; it is in {}, and only the primary document can be validated",
                describe(&others)
            )
        }));
    };
    let (separate, shared): (Vec<&Document>, Vec<&Document>) = others
        .into_iter()
        .partition(|document| document.kind.eq_ignore_ascii_case("EX-FILING FEES"));
    if !shared.is_empty() {
        return Err(FilingLoadError::Unsupported(format!(
            "inline XBRL spans several documents: besides the primary document '{filename}' it is in {}, and only the primary document can be validated",
            describe(&shared)
        )));
    }
    inline.findings.extend(separate.into_iter().map(|document| {
        ValidationFinding::new(
            "XBRL.INLINE.MEMBER_NOT_VALIDATED",
            "warning",
            format!(
                "The inline XBRL filing fee exhibit '{}' was not validated; only the primary document is supported",
                document.filename
            ),
        )
        .with_member(&document.filename)
    }));
    let source = source.to_string();
    Ok(SubmissionAssembly {
        manifest,
        inline,
        source,
    })
}

#[cfg(test)]
mod tests {
    use anyhow::Context as _;

    use super::{SubmissionAssembly, assemble_submission};
    use crate::{FilingLoadError, ValidationFinding};

    const INLINE: &str =
        "<html xmlns:ix=\"http://www.xbrl.org/2013/inlineXBRL\"><ix:header/></html>";
    const PLAIN: &str = "<html><body>Exhibit</body></html>";
    /// Accepted by EDGAR as HTML, but not well-formed XML.
    const LOOSE: &str = "<HTML><BODY>One&nbsp;two<BR></BODY></HTML>";

    /// Not well-formed XML either, and with no inline XBRL although they name
    /// its namespace.
    const LOOSE_UNUSED_PREFIX: &str =
        "<html xmlns:ix=\"http://www.xbrl.org/2013/inlineXBRL\"><body>x&nbsp;y<br></body></html>";
    const LOOSE_TEXT: &str =
        "<HTML><BODY>We file in http://www.xbrl.org/2013/inlineXBRL format<BR></BODY></HTML>";

    /// Builds a submission from (type, filename, payload) documents.
    fn submission(form: &str, documents: &[(&str, &str, &str)]) -> anyhow::Result<String> {
        use std::fmt::Write as _;
        let mut out = format!(
            "<SEC-DOCUMENT>\n<SEC-HEADER>\nACCESSION NUMBER: 1\nCONFORMED SUBMISSION TYPE: {form}\n</SEC-HEADER>\n"
        );
        for (index, (kind, filename, text)) in documents.iter().enumerate() {
            let sequence = index + 1;
            writeln!(
                out,
                "<DOCUMENT>\n<TYPE>{kind}\n<SEQUENCE>{sequence}\n<FILENAME>{filename}\n<TEXT>\n{text}\n</TEXT>\n</DOCUMENT>"
            )
            .context("write to string")?;
        }
        Ok(out + "</SEC-DOCUMENT>\n")
    }

    fn unsupported(submission: &str) -> anyhow::Result<String> {
        Ok(match assemble_submission(submission) {
            Err(FilingLoadError::Unsupported(message)) => message,
            other => anyhow::bail!("expected an unsupported submission, got {other:?}"),
        })
    }

    fn not_validated(assembly: &SubmissionAssembly) -> Vec<ValidationFinding> {
        let mut findings = assembly.report().findings;
        findings.retain(|finding| finding.rule_id == "XBRL.INLINE.MEMBER_NOT_VALIDATED");
        findings
    }

    #[test]
    fn inline_xbrl_only_in_an_exhibit_is_unsupported_and_names_it() -> anyhow::Result<()> {
        for cover in [PLAIN, LOOSE, LOOSE_UNUSED_PREFIX, LOOSE_TEXT] {
            let message = unsupported(&submission(
                "6-K",
                &[("6-K", "cover.htm", cover), ("EX-99.1", "ex99.htm", INLINE)],
            )?)?;
            anyhow::ensure!(
                message.contains("'cover.htm' has no inline XBRL")
                    && message.contains("'ex99.htm' (EX-99.1)"),
                "{message}"
            );
        }

        Ok(())
    }

    #[test]
    fn inline_xbrl_in_further_documents_is_unsupported() -> anyhow::Result<()> {
        // The second member reuses the primary's name; the third cannot be
        // parsed, which must not hide it.
        let broken = INLINE.replace("</html>", "<br></html>");
        let message = unsupported(&submission(
            "10-K",
            &[
                ("10-K", "main.htm", INLINE),
                ("EX-13", "main.htm", INLINE),
                ("EX-99.1", "EX99.HTM", &broken),
                ("EX-21", "ex21.htm", PLAIN),
            ],
        )?)?;
        anyhow::ensure!(
            message.contains("'main.htm' (EX-13), 'EX99.HTM' (EX-99.1), and"),
            "{message}"
        );

        Ok(())
    }

    #[test]
    fn unparsable_inline_exhibits_are_found_however_they_bind_the_namespace() -> anyhow::Result<()>
    {
        for text in [
            "<html xmlns:i = 'http://www.xbrl.org/2008/inlineXBRL'><i:header/><br></html>",
            "<html><br><header xmlns=\"http://www.xbrl.org/2013/inlineXBRL\"/></html>",
        ] {
            let message = unsupported(&submission(
                "10-K",
                &[("10-K", "main.htm", INLINE), ("EX-13", "ex13.htm", text)],
            )?)?;
            anyhow::ensure!(message.contains("'ex13.htm' (EX-13)"), "{message}");
        }

        Ok(())
    }

    #[test]
    fn exhibits_without_inline_markup_do_not_matter() -> anyhow::Result<()> {
        let mention = INLINE.replace("<ix:header/>", "");
        let assembly = assemble_submission(&submission(
            "10-K",
            &[
                ("10-K", "main.htm", INLINE),
                ("EX-21", "ex21.htm", PLAIN),
                ("EX-31", "ex31.htm", LOOSE),
                ("EX-99.1", "ex99.htm", &mention),
                ("EX-99.2", "ex99-2.htm", LOOSE_UNUSED_PREFIX),
                ("EX-99.3", "ex99-3.htm", LOOSE_TEXT),
                ("JSON", "MetaLinks.json", INLINE),
            ],
        )?)
        .context("assembly")?;
        anyhow::ensure!(assembly.primary_member() == "main.htm");
        anyhow::ensure!(not_validated(&assembly) == []);

        Ok(())
    }

    #[test]
    fn a_filing_fee_exhibit_is_a_warning() -> anyhow::Result<()> {
        let assembly = assemble_submission(&submission(
            "8-K",
            &[
                ("8-K", "main.htm", INLINE),
                ("EX-FILING FEES", "ffd.htm", INLINE),
            ],
        )?)
        .context("assembly")?;
        let findings = not_validated(&assembly);
        let [finding] = findings.as_slice() else {
            anyhow::bail!("expected one filing fee warning, got {findings:?}");
        };
        anyhow::ensure!(finding.severity == "warning");
        anyhow::ensure!(finding.member.as_deref() == Some("ffd.htm"));

        Ok(())
    }

    #[test]
    fn a_submission_without_inline_xbrl_is_unsupported_not_malformed() -> anyhow::Result<()> {
        let ownership = "<XML>\n<?xml version=\"1.0\"?>\n<ownershipDocument/>\n</XML>";
        for (form, filename, text) in [
            ("4", "form4.xml", ownership),
            ("8-K", "form8k.htm", LOOSE),
            ("8-K", "form8k.htm", PLAIN),
            ("8-K", "form8k.htm", LOOSE_UNUSED_PREFIX),
            ("8-K", "form8k.htm", LOOSE_TEXT),
            ("8-K", "form8k.txt", "Plain text & nothing else"),
        ] {
            let message = unsupported(&submission(form, &[(form, filename, text)])?)?;
            anyhow::ensure!(message == "the submission contains no inline XBRL");
        }
        let (manifest, _) =
            crate::load_from_submission(&submission("4", &[("4", "form4.xml", ownership)])?)
                .context("manifest")?;
        anyhow::ensure!(
            manifest.primary().context("ownership document")?.content()
                == Some("<?xml version=\"1.0\"?>\n<ownershipDocument/>")
        );

        Ok(())
    }

    #[test]
    fn a_malformed_inline_primary_is_still_malformed() -> anyhow::Result<()> {
        let broken = INLINE.replace("</html>", "<br></html>");
        let error = assemble_submission(&submission("10-K", &[("10-K", "main.htm", &broken)])?)
            .err()
            .context("malformed")?;
        anyhow::ensure!(matches!(error, FilingLoadError::Malformed(_)), "{error}");

        Ok(())
    }

    #[test]
    fn exhibit_namespaces_are_resolved_on_start_tags() -> anyhow::Result<()> {
        let escaped =
            r#"<html xmlns:n="http://www.xbrl.org/2013/inline&#88;BRL"><n:header/></html>"#;
        let message = unsupported(&submission(
            "10-Q",
            &[("10-Q", "q.htm", INLINE), ("EX-99", "extra.htm", escaped)],
        )?)?;
        anyhow::ensure!(message.contains("extra.htm"), "{message}");
        Ok(())
    }

    #[test]
    fn comments_and_rebound_prefixes_in_loose_html_do_not_add_members() -> anyhow::Result<()> {
        for html in [
            r#"<html xmlns:i="http://www.xbrl.org/2013/inlineXBRL"><br><!-- <i:header/> --></html>"#,
            r#"<html xmlns:i="http://www.xbrl.org/2013/inlineXBRL"><br><i:header xmlns:i="urn:other"/></html>"#,
            r#"<html><br><!-- <i:header xmlns:i="http://www.xbrl.org/2013/inlineXBRL"/> --></html>"#,
        ] {
            let filing = submission(
                "10-Q",
                &[("10-Q", "q.htm", INLINE), ("EX-99", "extra.htm", html)],
            )?;
            anyhow::ensure!(assemble_submission(&filing)?.primary_member() == "q.htm");
        }
        Ok(())
    }
}
