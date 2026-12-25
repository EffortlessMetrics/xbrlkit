//! Filing ingestion (folded into the public facade from the former
//! `xbrlkit-edgar` private scaffolding).

use serde::{Deserialize, Serialize};
use xbrlkit_validation::FilingHeader;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Attachment {
    pub name: String,
    pub kind: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct FilingIdentity {
    pub accession: String,
    /// The first CIK in the header.
    pub cik: Option<String>,
    /// Every further distinct CIK in the header, in header order, such as
    /// those of co-registrants. Omitted from JSON when empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub additional_ciks: Vec<String>,
    pub company_name: Option<String>,
    pub form: Option<String>,
    pub period_of_report: Option<String>,
    pub public_document_count: Option<u32>,
}

impl FilingIdentity {
    /// The header as input for [`xbrlkit_validation::FilingRunInput`].
    ///
    /// It lists every CIK in the header: one that is left out makes a valid
    /// co-registrant context look foreign.
    #[must_use]
    pub fn header(&self) -> FilingHeader {
        FilingHeader::new(
            self.form.clone(),
            self.cik
                .iter()
                .chain(&self.additional_ciks)
                .cloned()
                .collect(),
            self.period_of_report.clone(),
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Document {
    pub sequence: Option<u32>,
    pub kind: String,
    pub filename: String,
    pub description: Option<String>,
    pub is_primary: bool,
    /// Raw `<TEXT>` payload. Retained for processing but never part of the
    /// serialized manifest: a manifest is an index, not a copy of the filing.
    #[serde(skip)]
    pub text: Option<String>,
}

impl Document {
    /// The `<TEXT>` payload with the SEC `<XBRL>` transport wrapper removed.
    ///
    /// SEC wraps XBRL documents inside `<TEXT>` in a `<XBRL>` element that is
    /// not part of the filed document. Leaving it in place makes the payload
    /// non-well-formed XML because the XML declaration is no longer first.
    #[must_use]
    pub fn content(&self) -> Option<&str> {
        self.text.as_deref().map(strip_xbrl_transport_wrapper)
    }
}

/// Removes the `<XBRL>...</XBRL>` transport wrapper used inside `<TEXT>`.
#[must_use]
pub fn strip_xbrl_transport_wrapper(input: &str) -> &str {
    let body = input.trim_start_matches('\u{feff}').trim_start();
    let Some(rest) = body.strip_prefix("<XBRL>") else {
        return body;
    };
    let rest = rest.trim_start();
    let end = rest.trim_end();
    end.strip_suffix("</XBRL>")
        .map_or(body, |inner| inner.trim_end())
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct FilingManifest {
    pub filing: FilingIdentity,
    #[serde(default)]
    pub documents: Vec<Document>,
    #[serde(default)]
    pub primary_document: Option<String>,
}

impl FilingManifest {
    /// The document selected as the primary (inline) member, if any.
    #[must_use]
    pub fn primary(&self) -> Option<&Document> {
        self.primary_document.as_deref().and_then(|name| {
            self.documents
                .iter()
                .find(|document| document.is_primary && document.filename == name)
                .or_else(|| self.document(name))
        })
    }

    /// A document by file name.
    #[must_use]
    pub fn document(&self, filename: &str) -> Option<&Document> {
        self.documents
            .iter()
            .find(|document| document.filename == filename)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum FilingLoadError {
    #[error("missing required field: {0}")]
    Missing(String),
    #[error("malformed submission: {0}")]
    Malformed(String),
    #[error("unsupported input: {0}")]
    Unsupported(String),
}

/// The first non-empty value of any of `keys`.
fn header_value(input: &str, keys: &[&str]) -> Option<String> {
    header_values(input, keys).next()
}

/// Every non-empty value of any of `keys`, in header order.
///
/// Real submissions separate the key from the value with tabs; hand-built
/// fixtures use spaces. Both are accepted, and the key prefix is matched
/// without a trailing space so a tab or multiple spaces do not defeat it.
fn header_values(input: &str, keys: &[&str]) -> impl Iterator<Item = String> {
    input.lines().filter_map(|line| {
        let trimmed = line.trim();
        let trimmed = trimmed
            .strip_prefix("<SEC-HEADER>")
            .unwrap_or(trimmed)
            .trim_start_matches('\u{feff}')
            .trim();
        keys.iter().find_map(|key| {
            let value = trimmed
                .strip_prefix(key)?
                .trim_start_matches([':', ' ', '\t'])
                .trim();
            (!value.is_empty()).then(|| value.to_string())
        })
    })
}

pub fn parse_identity(input: &str) -> Result<FilingIdentity, FilingLoadError> {
    // The filing identity belongs to the header, not to document content.
    let before_documents = find_ci(input, "<DOCUMENT>").map_or(input, |end| &input[..end]);
    let header = find_ci(before_documents, "<SEC-HEADER>").map_or(before_documents, |start| {
        let header = &before_documents[start..];
        find_ci(header, "</SEC-HEADER>").map_or(header, |end| &header[..end])
    });
    let accession = header_value(header, &["ACCESSION NUMBER:"])
        .ok_or_else(|| FilingLoadError::Missing("accession number".to_string()))?;
    let mut ciks = Vec::new();
    for cik in header_values(header, &["CENTRAL INDEX KEY:"]) {
        if !ciks.contains(&cik) {
            ciks.push(cik);
        }
    }
    let mut ciks = ciks.into_iter();
    let company_name = header_value(header, &["COMPANY CONFORMED NAME:"]);
    let form = header_value(header, &["CONFORMED SUBMISSION TYPE:", "FORM TYPE:"]);
    let period_of_report = header_value(header, &["CONFORMED PERIOD OF REPORT:"]);
    let public_document_count = header_value(header, &["PUBLIC DOCUMENT COUNT:"])
        .and_then(|value| value.parse::<u32>().ok());

    Ok(FilingIdentity {
        accession,
        cik: ciks.next(),
        additional_ciks: ciks.collect(),
        company_name,
        form,
        period_of_report,
        public_document_count,
    })
}

fn find_ci(haystack: &str, needle: &str) -> Option<usize> {
    haystack
        .to_ascii_lowercase()
        .find(&needle.to_ascii_lowercase())
}

fn strip_leading_line_break(value: &str) -> &str {
    value
        .strip_prefix("\r\n")
        .or_else(|| value.strip_prefix('\n'))
        .unwrap_or(value)
}

/// Parses `<DOCUMENT>` blocks from an SGML submission.
///
/// Field tags are read only from the block header (before `<TEXT>`) so
/// document bodies that happen to contain `<TYPE>` or `<FILENAME>` text do not
/// corrupt the index. The `<TEXT>` payload is retained on the document.
fn parse_documents(input: &str) -> Result<Vec<Document>, FilingLoadError> {
    let malformed = |message: &str| FilingLoadError::Malformed(message.to_string());
    let mut documents = Vec::new();
    let mut rest = input;
    while let Some(start) = find_ci(rest, "<DOCUMENT>") {
        let after = &rest[start + "<DOCUMENT>".len()..];
        let Some(end) = find_ci(after, "</DOCUMENT>") else {
            return Err(malformed("missing closing </DOCUMENT>"));
        };
        let block = &after[..end];
        if block
            .lines()
            .any(|line| line.trim().eq_ignore_ascii_case("<DOCUMENT>"))
        {
            return Err(malformed(
                "a <DOCUMENT> opened before the previous document closed",
            ));
        }
        rest = &after[end + "</DOCUMENT>".len()..];

        let (meta, text) = if let Some(text_start) = find_ci(block, "<TEXT>") {
            let payload_start = text_start + "<TEXT>".len();
            let Some(offset) = find_ci(&block[payload_start..], "</TEXT>") else {
                return Err(malformed("missing closing </TEXT>"));
            };
            let payload = strip_leading_line_break(&block[payload_start..payload_start + offset]);
            let body = payload.trim_start_matches('\u{feff}').trim();
            if body.starts_with("<XBRL>") && !body.ends_with("</XBRL>") {
                return Err(malformed("missing closing </XBRL> transport tag"));
            }
            (&block[..text_start], Some(payload.to_string()))
        } else {
            (block, None)
        };

        let mut document = Document {
            text,
            ..Document::default()
        };
        for line in meta.lines() {
            let trimmed = line.trim();
            if let Some(value) = trimmed
                .strip_prefix("<TYPE>")
                .or_else(|| trimmed.strip_prefix("TYPE:"))
            {
                document.kind = value.trim().to_string();
            } else if let Some(value) = trimmed
                .strip_prefix("<SEQUENCE>")
                .or_else(|| trimmed.strip_prefix("SEQUENCE:"))
            {
                document.sequence = value.trim().parse().ok();
            } else if let Some(value) = trimmed
                .strip_prefix("<FILENAME>")
                .or_else(|| trimmed.strip_prefix("FILENAME:"))
            {
                document.filename = value.trim().to_string();
            } else if let Some(value) = trimmed
                .strip_prefix("<DESCRIPTION>")
                .or_else(|| trimmed.strip_prefix("DESCRIPTION:"))
            {
                document.description = Some(value.trim().to_string());
            }
        }
        if !document.filename.is_empty() {
            documents.push(document);
        }
    }
    Ok(documents)
}

/// Loads a filing manifest from a complete SGML submission.
///
/// # Errors
/// Returns an error when the header cannot be parsed, when no documents are
/// present, when a document or payload is incomplete, or when the declared
/// `PUBLIC DOCUMENT COUNT` disagrees with the documents actually loaded.
pub fn load_from_submission(
    input: &str,
) -> Result<(FilingManifest, xbrlkit_receipts::Receipt), FilingLoadError> {
    if !input.contains("<SEC-DOCUMENT>") && !input.contains("<SEC-HEADER>") {
        return Err(FilingLoadError::Unsupported(
            "expected a complete SEC submission containing <SEC-HEADER> and <DOCUMENT> blocks"
                .to_string(),
        ));
    }
    let filing = parse_identity(input)?;
    let mut documents = parse_documents(input)?;
    if documents.is_empty() {
        return Err(FilingLoadError::Malformed(
            "no complete <DOCUMENT> entries".to_string(),
        ));
    }
    if let Some(declared) = filing.public_document_count {
        let loaded = u32::try_from(documents.len()).unwrap_or(u32::MAX);
        if declared != loaded {
            return Err(FilingLoadError::Malformed(format!(
                "declared PUBLIC DOCUMENT COUNT {declared} but loaded {loaded} document(s)"
            )));
        }
    }
    let by_form = |document: &Document| {
        filing
            .form
            .as_deref()
            .is_some_and(|form| document.kind.eq_ignore_ascii_case(form))
    };
    let primary_index = documents
        .iter()
        .position(|document| by_form(document) && document.sequence == Some(1))
        .or_else(|| documents.iter().position(by_form))
        .or_else(|| {
            documents
                .iter()
                .position(|document| document.sequence == Some(1))
        })
        .unwrap_or(0);
    documents[primary_index].is_primary = true;
    let primary_document = Some(documents[primary_index].filename.clone());
    let manifest = FilingManifest {
        filing,
        documents,
        primary_document,
    };
    let receipt = xbrlkit_receipts::Receipt::new(
        "filing.manifest",
        manifest.filing.accession.clone(),
        xbrlkit_receipts::RunResult::Success,
    );
    Ok((manifest, receipt))
}

#[cfg(test)]
mod tests {
    use super::{FilingLoadError, load_from_submission, parse_documents, parse_identity};

    const TABBED: &str = "<SEC-DOCUMENT>0000320193-26-000026.txt : 20261103\n\
<SEC-HEADER>0000320193-26-000026.hdr.sgml : 20261103\n\
<ACCEPTANCE-DATETIME>20261103080515\n\
ACCESSION NUMBER:\t\t0000320193-26-000026\n\
CONFORMED SUBMISSION TYPE:\t10-K\n\
PUBLIC DOCUMENT COUNT:\t\t2\n\
CONFORMED PERIOD OF REPORT:\t20260926\n\
FILED AS OF DATE:\t\t20261103\n\
\n\
FILER:\n\
\tCOMPANY DATA:\t\n\
\t\tCOMPANY CONFORMED NAME:\t\t\tApple Inc.\n\
\t\tCENTRAL INDEX KEY:\t\t\t0000320193\n\
</SEC-HEADER>\n\
<DOCUMENT>\n\
<TYPE>10-K\n\
<SEQUENCE>1\n\
<FILENAME>aapl.htm\n\
<TEXT>\n\
<html><body><TYPE>not-a-document-tag</TYPE></body></html>\n\
</TEXT>\n\
</DOCUMENT>\n\
<DOCUMENT>\n\
<TYPE>EX-21.1\n\
<SEQUENCE>2\n\
<FILENAME>ex21.htm\n\
<DESCRIPTION>Subsidiaries\n\
<TEXT>\n\
<table></table>\n\
</TEXT>\n\
</DOCUMENT>\n";

    #[test]
    fn parses_tab_separated_header_fields() {
        let identity = parse_identity(TABBED).expect("identity");
        assert_eq!(identity.accession, "0000320193-26-000026");
        assert_eq!(identity.form.as_deref(), Some("10-K"));
        assert_eq!(identity.cik.as_deref(), Some("0000320193"));
        assert_eq!(identity.company_name.as_deref(), Some("Apple Inc."));
        assert_eq!(identity.period_of_report.as_deref(), Some("20260926"));
        assert_eq!(identity.public_document_count, Some(2));
    }

    #[test]
    fn header_lists_every_distinct_cik_and_leaves_single_filer_json_unchanged() {
        let single = parse_identity(TABBED).expect("identity");
        assert_eq!(single.header().ciks, ["0000320193"]);
        let json = serde_json::to_string(&single).expect("json");
        assert!(!json.contains("additional_ciks"), "{json}");

        let filer = |cik: &str| format!("FILER:\n\tCOMPANY DATA:\n\t\tCENTRAL INDEX KEY:\t{cik}\n");
        let combined = TABBED.replace(
            "</SEC-HEADER>",
            &format!(
                "{}{}{}</SEC-HEADER>",
                filer("0000000002"),
                filer("0000320193"),
                filer("0000000001")
            ),
        );
        let identity = parse_identity(&combined).expect("identity");
        assert_eq!(identity.cik.as_deref(), Some("0000320193"));
        assert_eq!(
            identity.header().ciks,
            ["0000320193", "0000000002", "0000000001"]
        );
    }

    #[test]
    fn retains_text_payloads_and_ignores_tags_inside_bodies() {
        let documents = parse_documents(TABBED).expect("complete documents");
        assert_eq!(documents.len(), 2);
        assert_eq!(documents[0].filename, "aapl.htm");
        assert_eq!(documents[0].kind, "10-K");
        assert!(
            documents[0]
                .text
                .as_deref()
                .is_some_and(|text| text.contains("not-a-document-tag"))
        );
        assert_eq!(documents[1].description.as_deref(), Some("Subsidiaries"));
        assert_eq!(documents[1].text.as_deref(), Some("<table></table>\n"));
    }

    #[test]
    fn rejects_document_count_mismatch() {
        let tampered = TABBED.replace("PUBLIC DOCUMENT COUNT:\t\t2", "PUBLIC DOCUMENT COUNT:\t\t7");
        assert!(tampered.contains("PUBLIC DOCUMENT COUNT:\t\t7"));
        let error = load_from_submission(&tampered).expect_err("count mismatch");
        assert!(matches!(error, FilingLoadError::Malformed(ref message) if message.contains('7')));
    }

    #[test]
    fn rejects_prebuilt_report_json_as_unsupported() {
        let error = load_from_submission("{\"members\":[],\"facts\":[]}").expect_err("unsupported");
        assert!(matches!(error, FilingLoadError::Unsupported(_)));
    }

    #[test]
    fn identity_ignores_metadata_from_document_bodies() {
        let without_count = TABBED.replace("PUBLIC DOCUMENT COUNT:\t\t2\n", "");
        let submission = without_count.replace(
            "<table></table>",
            "<table>\nPUBLIC DOCUMENT COUNT: 9\n</table>",
        );
        let (manifest, _) = load_from_submission(&submission).expect("count is optional");
        assert_eq!(manifest.filing.public_document_count, None);

        let without_accession = TABBED
            .replace("ACCESSION NUMBER:\t\t0000320193-26-000026\n", "")
            .replace(
                "<table></table>",
                "<table>\nACCESSION NUMBER: example\n</table>",
            );
        assert!(matches!(
            parse_identity(&without_accession),
            Err(FilingLoadError::Missing(_))
        ));
    }

    #[test]
    fn rejects_incomplete_document_or_payload() {
        for (submission, missing_tag) in [
            (format!("{TABBED}<DOCUMENT>\n"), "</DOCUMENT>"),
            (TABBED.replacen("</TEXT>", "", 1), "</TEXT>"),
            (
                TABBED.replacen("<TEXT>\n<html>", "<TEXT>\n<XBRL>\n<html>", 1),
                "</XBRL>",
            ),
        ] {
            let error = load_from_submission(&submission).expect_err("submission is incomplete");
            assert!(
                matches!(error, FilingLoadError::Malformed(ref message) if message.contains(missing_tag)),
                "{error}"
            );
        }
    }

    #[test]
    fn selects_the_primary_document_by_form() {
        let submission = TABBED
            .replace(
                "<TYPE>10-K\n<SEQUENCE>1\n<FILENAME>aapl.htm",
                "<TYPE>EX-21.1\n<SEQUENCE>1\n<FILENAME>primary.htm",
            )
            .replace(
                "<TYPE>EX-21.1\n<SEQUENCE>2\n<FILENAME>ex21.htm",
                "<TYPE>10-K\n<SEQUENCE>2\n<FILENAME>primary.htm",
            );
        let (manifest, _) = load_from_submission(&submission).expect("manifest");
        assert_eq!(manifest.primary_document.as_deref(), Some("primary.htm"));
        let primary = manifest.primary().expect("primary document");
        assert_eq!(primary.kind, "10-K");
        assert_eq!(primary.sequence, Some(2));
        assert_eq!(primary.content(), Some("<table></table>\n"));
        assert_eq!(
            manifest
                .documents
                .iter()
                .filter(|doc| doc.is_primary)
                .count(),
            1
        );
    }
}
