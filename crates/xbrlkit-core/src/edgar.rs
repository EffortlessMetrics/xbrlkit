//! Filing ingestion (folded into the public facade from the former
//! `xbrlkit-edgar` private scaffolding).

use serde::{Deserialize, Serialize};
use xbrlkit_report_types::ValidationFinding;
use xbrlkit_validation::FilingHeader;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Attachment {
    pub name: String,
    pub kind: String,
}

/// One party named in the submission header, such as a filer or an issuer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Registrant {
    /// The header block that names the party, such as `FILER`,
    /// `SUBJECT COMPANY`, `FILED BY` or `REPORTING-OWNER`. `None` when the
    /// header has no such block heading.
    pub role: Option<String>,
    pub cik: Option<String>,
    pub company_name: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct FilingIdentity {
    pub accession: String,
    /// The first CIK in the header.
    pub cik: Option<String>,
    /// The first company name in the header.
    pub company_name: Option<String>,
    /// Every party in the header, in header order, including the first and any
    /// co-registrants. A party with several roles is listed once for each.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub registrants: Vec<Registrant>,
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
        let mut ciks: Vec<String> = Vec::new();
        for cik in self.cik.iter().chain(
            self.registrants
                .iter()
                .filter_map(|party| party.cik.as_ref()),
        ) {
            if !ciks.contains(cik) {
                ciks.push(cik.clone());
            }
        }
        FilingHeader::new(self.form.clone(), ciks, self.period_of_report.clone())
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
    /// The `<TEXT>` payload with its SEC transport wrapper removed.
    ///
    /// SEC wraps XBRL documents inside `<TEXT>` in a `<XBRL>` element, and other
    /// XML documents in `<XML>`, that is not part of the filed document. Leaving it in place makes the payload
    /// non-well-formed XML because the XML declaration is no longer first.
    #[must_use]
    pub fn content(&self) -> Option<&str> {
        self.text.as_deref().map(strip_xbrl_transport_wrapper)
    }
}

/// The tags of the transport wrappers used inside `<TEXT>`.
const TRANSPORT_WRAPPERS: [(&str, &str); 2] = [("<XBRL>", "</XBRL>"), ("<XML>", "</XML>")];

/// Removes the `<XBRL>` or `<XML>` transport wrapper used inside `<TEXT>`.
#[must_use]
pub fn strip_xbrl_transport_wrapper(input: &str) -> &str {
    let body = input.trim_start_matches('\u{feff}').trim_start();
    TRANSPORT_WRAPPERS
        .iter()
        .find_map(|(open, close)| body.strip_prefix(open)?.trim().strip_suffix(close))
        .map_or(body, str::trim_end)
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

    /// A warning when the header's `PUBLIC DOCUMENT COUNT` differs from the
    /// documents in the submission.
    ///
    /// EDGAR publishes complete submissions that declare a few more documents
    /// than they contain, so this is not an error in the filing, but it may
    /// also mean that a document is missing.
    #[must_use]
    pub fn document_count_warning(&self) -> Option<ValidationFinding> {
        let declared = self.filing.public_document_count?;
        let present = self.documents.len();
        (usize::try_from(declared) != Ok(present)).then(|| {
            ValidationFinding::new(
                "SEC.SUBMISSION.DOCUMENT_COUNT",
                "warning",
                format!(
                    "The submission header declares {declared} public document(s) but the submission contains {present}"
                ),
            )
        })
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
    input
        .lines()
        .find_map(|line| keys.iter().find_map(|key| line_value(line, key)))
}

/// The non-empty value of `key` on a header `line`.
///
/// Real submissions separate the key from the value with tabs; hand-built
/// fixtures use spaces. Both are accepted, and the key prefix is matched
/// without a trailing space so a tab or multiple spaces do not defeat it.
fn line_value(line: &str, key: &str) -> Option<String> {
    let trimmed = line.trim();
    let value = trimmed
        .strip_prefix("<SEC-HEADER>")
        .unwrap_or(trimmed)
        .trim_start_matches('\u{feff}')
        .trim()
        .strip_prefix(key)?
        .trim_start_matches([':', ' ', '\t'])
        .trim();
    (!value.is_empty()).then(|| value.to_string())
}

/// Every party in the header.
///
/// An unindented heading such as `FILER:` opens a block. A repeated name or CIK
/// starts another party even without a heading, so none is dropped.
fn parse_registrants(header: &str) -> Vec<Registrant> {
    let mut registrants = Vec::new();
    let mut current = Registrant::default();
    let mut finish = |party: Registrant| {
        if party.cik.is_some() || party.company_name.is_some() {
            registrants.push(party);
        }
    };
    for line in header.lines() {
        if let Some(role) = line.trim_end().strip_suffix(':')
            && !role.starts_with(char::is_whitespace)
        {
            finish(std::mem::replace(
                &mut current,
                Registrant {
                    role: Some(role.to_string()),
                    ..Registrant::default()
                },
            ));
            continue;
        }
        let name = line_value(line, "COMPANY CONFORMED NAME:");
        let cik = line_value(line, "CENTRAL INDEX KEY:");
        if (name.is_some() && current.company_name.is_some())
            || (cik.is_some() && current.cik.is_some())
        {
            let next = Registrant {
                role: current.role.clone(),
                ..Registrant::default()
            };
            finish(std::mem::replace(&mut current, next));
        }
        current.company_name = name.or(current.company_name);
        current.cik = cik.or(current.cik);
    }
    finish(current);
    registrants
}

pub fn parse_identity(input: &str) -> Result<FilingIdentity, FilingLoadError> {
    // The filing identity belongs to the header, not to document content.
    let before_documents = split_tag(input, "<DOCUMENT>").map_or(input, |(before, _)| before);
    let header =
        before_documents
            .split_once("<SEC-HEADER>")
            .map_or(before_documents, |(_, body)| {
                body.split_once("</SEC-HEADER>")
                    .map_or(body, |(header, _)| header)
            });
    let accession = header_value(header, &["ACCESSION NUMBER:"])
        .ok_or_else(|| FilingLoadError::Missing("accession number".to_string()))?;
    let company_name = header_value(header, &["COMPANY CONFORMED NAME:"]);
    let form = header_value(header, &["CONFORMED SUBMISSION TYPE:", "FORM TYPE:"]);
    let period_of_report = header_value(header, &["CONFORMED PERIOD OF REPORT:"]);
    let public_document_count = header_value(header, &["PUBLIC DOCUMENT COUNT:"])
        .map(|value| {
            value.parse::<u32>().map_err(|_| {
                FilingLoadError::Malformed(format!(
                    "PUBLIC DOCUMENT COUNT {value:?} is not a document count"
                ))
            })
        })
        .transpose()?;

    Ok(FilingIdentity {
        accession,
        cik: header_value(header, &["CENTRAL INDEX KEY:"]),
        company_name,
        registrants: parse_registrants(header),
        form,
        period_of_report,
        public_document_count,
    })
}

/// Split at the first SGML transport tag at the start of a line.
/// EDGAR writes these tags in upper case. A lowercase end tag in an SVG or
/// a marker within a line belongs to the document itself.
fn split_tag<'a>(input: &'a str, tag: &str) -> Option<(&'a str, &'a str)> {
    input.match_indices(tag).find_map(|(at, _)| {
        let (before, rest) = input.split_at_checked(at)?;
        if !before.is_empty() && !before.ends_with('\n') {
            return None;
        }
        Some((before, rest.strip_prefix(tag)?))
    })
}

/// Whether a line of `input` is one of `tags` in any case or indentation.
fn has_stray_tag(input: &str, tags: &[&str]) -> bool {
    input.lines().any(|line| {
        let line = line.trim();
        tags.iter().any(|tag| line.eq_ignore_ascii_case(tag))
    })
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
///
/// Also returns whether `</SEC-DOCUMENT>` follows the last document. Without
/// it, documents may have been cut off the end.
fn parse_documents(input: &str) -> Result<(Vec<Document>, bool), FilingLoadError> {
    let malformed = |message: &str| FilingLoadError::Malformed(message.to_string());
    let mut documents = Vec::new();
    let mut rest = input;
    loop {
        let next = split_tag(rest, "<DOCUMENT>");
        let between = next.map_or(rest, |(before, _)| before);
        if has_stray_tag(between, &["<DOCUMENT>", "</DOCUMENT>"]) {
            return Err(malformed(
                "a <DOCUMENT> or </DOCUMENT> tag does not delimit a document",
            ));
        }
        let Some((_, after)) = next else {
            break;
        };
        let (block, remaining) = split_tag(after, "</DOCUMENT>")
            .ok_or_else(|| malformed("missing closing </DOCUMENT>"))?;
        if split_tag(block, "<DOCUMENT>").is_some() {
            return Err(malformed(
                "a <DOCUMENT> opened before the previous document closed",
            ));
        }
        rest = remaining;

        let (meta, text) = if let Some((meta, payload)) = split_tag(block, "<TEXT>") {
            let (payload, after_text) = split_tag(payload, "</TEXT>")
                .ok_or_else(|| malformed("missing closing </TEXT>"))?;
            if !after_text.trim().is_empty() {
                return Err(malformed("content between </TEXT> and </DOCUMENT>"));
            }
            let payload = strip_leading_line_break(payload);
            let body = payload.trim_start_matches('\u{feff}').trim();
            for (open, close) in TRANSPORT_WRAPPERS {
                if body.starts_with(open) && !body.ends_with(close) {
                    return Err(malformed(&format!("missing closing {close} transport tag")));
                }
            }
            (meta, Some(payload.to_string()))
        } else {
            (block, None)
        };
        if has_stray_tag(meta, &["<TEXT>", "</TEXT>"]) {
            return Err(malformed(
                "a <TEXT> or </TEXT> tag does not delimit a payload",
            ));
        }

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
        if document.filename.is_empty() {
            return Err(FilingLoadError::Malformed(format!(
                "document {} has no <FILENAME>",
                documents.len().saturating_add(1)
            )));
        }
        documents.push(document);
    }
    let terminated = rest.trim() == "</SEC-DOCUMENT>";
    Ok((documents, terminated))
}

/// Loads a filing manifest from a complete SGML submission.
///
/// # Errors
/// Returns an error when the header cannot be parsed, when no documents are
/// present, when a document or payload is incomplete or a document has no
/// `<FILENAME>`, or when the submission contains more documents than its
/// `PUBLIC DOCUMENT COUNT` declares.
///
/// Fewer documents than declared are an error only when `</SEC-DOCUMENT>` does
/// not follow the last one, because the submission is then truncated. EDGAR
/// publishes complete submissions with such a count; for those the receipt
/// carries the message of [`FilingManifest::document_count_warning`] as a note.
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
    let (mut documents, terminated) = parse_documents(input)?;
    if documents.is_empty() {
        return Err(FilingLoadError::Malformed(
            "no complete <DOCUMENT> entries".to_string(),
        ));
    }
    if let Some(declared) = filing.public_document_count {
        let loaded = u32::try_from(documents.len()).unwrap_or(u32::MAX);
        if declared < loaded || (declared > loaded && !terminated) {
            let truncated = if declared > loaded {
                " and found no closing </SEC-DOCUMENT>"
            } else {
                ""
            };
            return Err(FilingLoadError::Malformed(format!(
                "declared PUBLIC DOCUMENT COUNT {declared} but loaded {loaded} document(s){truncated}"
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
    let primary = documents
        .get_mut(primary_index)
        .ok_or_else(|| FilingLoadError::Missing("primary document".to_string()))?;
    primary.is_primary = true;
    let primary_document = Some(primary.filename.clone());
    let manifest = FilingManifest {
        filing,
        documents,
        primary_document,
    };
    let mut receipt = xbrlkit_receipts::Receipt::new(
        "filing.manifest",
        manifest.filing.accession.clone(),
        xbrlkit_receipts::RunResult::Success,
    );
    receipt.notes.extend(
        manifest
            .document_count_warning()
            .map(|finding| finding.message),
    );
    Ok((manifest, receipt))
}

#[cfg(test)]
mod tests {
    use anyhow::Context as _;

    use super::{
        FilingLoadError, Registrant, load_from_submission, parse_documents, parse_identity,
    };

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
    fn records_every_party_in_the_header_with_its_role() -> anyhow::Result<()> {
        let single = parse_identity(TABBED).context("identity")?;
        anyhow::ensure!(single.header().ciks == ["0000320193"]);
        anyhow::ensure!(
            single.registrants == [registrant(Some("FILER"), "0000320193", "Apple Inc.")]
        );

        let block = |heading: &str, cik: &str, name: &str| {
            format!(
                "{heading}\n\tCOMPANY DATA:\t\n\t\tCOMPANY CONFORMED NAME:\t{name}\n\
                 \t\tCENTRAL INDEX KEY:\t{cik}\n\tFILING VALUES:\n\t\tFORM TYPE:\t10-K\n\
                 \tFORMER COMPANY:\t\n\t\tFORMER CONFORMED NAME:\tOld\n\n"
            )
        };
        let combined = TABBED.replace(
            "</SEC-HEADER>",
            &format!(
                "{}{}{}</SEC-HEADER>",
                block("FILER:", "0000000002", "Subsidiary Two"),
                block("SUBJECT COMPANY:\t", "0000320193", "Apple Inc."),
                // Not under a heading of its own.
                block("", "0000000001", "Subsidiary One"),
            ),
        );
        let identity = parse_identity(&combined).context("identity")?;
        anyhow::ensure!(identity.cik.as_deref() == Some("0000320193"));
        anyhow::ensure!(identity.company_name.as_deref() == Some("Apple Inc."));
        anyhow::ensure!(
            identity.registrants
                == [
                    registrant(Some("FILER"), "0000320193", "Apple Inc."),
                    registrant(Some("FILER"), "0000000002", "Subsidiary Two"),
                    registrant(Some("SUBJECT COMPANY"), "0000320193", "Apple Inc."),
                    registrant(Some("SUBJECT COMPANY"), "0000000001", "Subsidiary One"),
                ]
        );
        anyhow::ensure!(identity.header().ciks == ["0000320193", "0000000002", "0000000001"]);

        Ok(())
    }

    fn registrant(role: Option<&str>, cik: &str, name: &str) -> Registrant {
        Registrant {
            role: role.map(str::to_string),
            cik: Some(cik.to_string()),
            company_name: Some(name.to_string()),
        }
    }

    #[test]
    fn retains_text_payloads_and_ignores_tags_inside_bodies() -> anyhow::Result<()> {
        let (documents, _) = parse_documents(TABBED).context("complete documents")?;
        let [primary, exhibit] = documents.as_slice() else {
            anyhow::bail!("expected two documents, got {}", documents.len());
        };
        anyhow::ensure!(primary.filename == "aapl.htm");
        anyhow::ensure!(primary.kind == "10-K");
        anyhow::ensure!(
            primary
                .text
                .as_deref()
                .is_some_and(|text| text.contains("not-a-document-tag"))
        );
        anyhow::ensure!(exhibit.description.as_deref() == Some("Subsidiaries"));
        anyhow::ensure!(exhibit.text.as_deref() == Some("<table></table>\n"));

        Ok(())
    }

    #[test]
    fn rejects_document_count_mismatch() {
        let tampered = TABBED.replace("PUBLIC DOCUMENT COUNT:\t\t2", "PUBLIC DOCUMENT COUNT:\t\t7");
        assert!(tampered.contains("PUBLIC DOCUMENT COUNT:\t\t7"));
        let error = load_from_submission(&tampered).expect_err("count mismatch");
        assert!(matches!(error, FilingLoadError::Malformed(ref message) if message.contains('7')));
    }

    #[test]
    fn a_complete_submission_may_declare_more_documents_than_it_contains() -> anyhow::Result<()> {
        // EDGAR's published files skip the SEQUENCE of the absent document.
        let short = TABBED
            .replace("PUBLIC DOCUMENT COUNT:\t\t2", "PUBLIC DOCUMENT COUNT:\t\t3")
            .replace("<SEQUENCE>2", "<SEQUENCE>3")
            + "</SEC-DOCUMENT>\n";
        let (manifest, receipt) = load_from_submission(&short).context("complete submission")?;
        anyhow::ensure!(manifest.documents.len() == 2);
        anyhow::ensure!(
            manifest
                .documents
                .get(1)
                .context("second document")?
                .sequence
                == Some(3)
        );
        let warning = manifest.document_count_warning().context("warning")?;
        anyhow::ensure!(warning.rule_id == "SEC.SUBMISSION.DOCUMENT_COUNT");
        anyhow::ensure!(warning.severity == "warning");
        anyhow::ensure!(receipt.notes == [warning.message]);

        for suffix in ["trailing data", "</SEC-DOCUMENT>", "<DOCUMENT"] {
            anyhow::ensure!(
                matches!(
                    load_from_submission(&format!("{short}{suffix}")),
                    Err(FilingLoadError::Malformed(_))
                ),
                "data after the terminator: {suffix}"
            );
        }

        let inline = short.replace(
            "<html>",
            "<html xmlns:ix=\"http://www.xbrl.org/2013/inlineXBRL\"><ix:header/>",
        );
        let assembly = crate::assemble_submission(&inline).context("assembly")?;
        anyhow::ensure!(
            assembly
                .report()
                .findings
                .iter()
                .any(|finding| finding.rule_id == "SEC.SUBMISSION.DOCUMENT_COUNT")
        );

        let (manifest, receipt) = load_from_submission(TABBED).context("matching count")?;
        anyhow::ensure!(manifest.document_count_warning() == None);
        anyhow::ensure!(receipt.notes == Vec::<String>::new());

        // More documents than declared is still an error.
        let extra = short.replace("PUBLIC DOCUMENT COUNT:\t\t3", "PUBLIC DOCUMENT COUNT:\t\t1");
        anyhow::ensure!(matches!(
            load_from_submission(&extra),
            Err(FilingLoadError::Malformed(_))
        ));

        Ok(())
    }

    #[test]
    fn never_drops_a_document_silently() -> anyhow::Result<()> {
        for count in ["PUBLIC DOCUMENT COUNT:\t\t2\n", ""] {
            let submission = TABBED.replace("PUBLIC DOCUMENT COUNT:\t\t2\n", count);
            for (from, to, expected) in [
                ("<FILENAME>ex21.htm\n", "", "document 2 has no <FILENAME>"),
                ("<DOCUMENT>\n<TYPE>EX", "<TYPE>EX", "</DOCUMENT> tag"),
                (
                    "<DOCUMENT>\n<TYPE>EX",
                    "<document>\n<TYPE>EX",
                    "<DOCUMENT> or",
                ),
                ("<TEXT>\n<table>", "<table>", "</TEXT> tag"),
            ] {
                anyhow::ensure!(submission.contains(from), "{from}");
                let tampered = submission.replace(from, to) + "</SEC-DOCUMENT>\n";
                let error = load_from_submission(&tampered).err().context(expected)?;
                anyhow::ensure!(
                    matches!(error, FilingLoadError::Malformed(ref message) if message.contains(expected)),
                    "{error}"
                );
            }
        }

        Ok(())
    }

    #[test]
    fn rejects_an_unreadable_document_count() -> anyhow::Result<()> {
        let submission = TABBED.replace("COUNT:\t\t2", "COUNT:\t\ttwo");
        let error = load_from_submission(&submission)
            .err()
            .context("not a number")?;
        anyhow::ensure!(
            matches!(error, FilingLoadError::Malformed(ref message) if message.contains("\"two\"")),
            "{error}"
        );

        Ok(())
    }

    #[test]
    fn transport_tags_are_upper_case_at_the_start_of_a_line() -> anyhow::Result<()> {
        let body = "<svg>\n<text>a\n</text>\n</svg>\n<!-- </TEXT> -->\n<document>\n</document>\n";
        let submission = TABBED.replace("<table></table>\n", body);
        let (manifest, _) = load_from_submission(&submission).context("manifest")?;
        anyhow::ensure!(
            manifest
                .documents
                .get(1)
                .context("second document")?
                .text
                .as_deref()
                == Some(body)
        );

        let trailing = TABBED.replace("<table></table>\n", "<table>\n</TEXT>\n</table>\n");
        let error = load_from_submission(&trailing)
            .err()
            .context("content after </TEXT>")?;
        anyhow::ensure!(
            matches!(error, FilingLoadError::Malformed(ref message) if message.contains("content between")),
            "{error}"
        );

        Ok(())
    }

    #[test]
    fn splitting_does_not_rescan_the_remaining_submission_per_document() -> anyhow::Result<()> {
        // Passes over the rest of the submission for every document would read
        // about 3 GB here, so this generous limit still fails a quadratic splitter.
        let count = 2_000;
        let mut submission = "<SEC-HEADER>\nACCESSION NUMBER: 1\n</SEC-HEADER>\n".to_string();
        let body = "x".repeat(700);
        for _ in 0..count {
            submission.push_str("<DOCUMENT>\n<FILENAME>a.htm\n<TEXT>\n");
            submission.push_str(&body);
            submission.push_str("\n</TEXT>\n</DOCUMENT>\n");
        }
        let started = std::time::Instant::now();
        let (documents, _) = parse_documents(&submission).context("documents")?;
        anyhow::ensure!(documents.len() == count);
        anyhow::ensure!(started.elapsed() < std::time::Duration::from_secs(5));

        Ok(())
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
            (
                TABBED.replacen("<TEXT>\n<html>", "<TEXT>\n<XML>\n<html>", 1),
                "</XML>",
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
