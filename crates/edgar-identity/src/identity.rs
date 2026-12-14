//! Edgar filing identity types.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct FilingIdentity {
    pub accession: String,
    pub cik: Option<String>,
    pub company_name: Option<String>,
    pub form: Option<String>,
    pub period_of_report: Option<String>,
    pub public_document_count: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Document {
    pub sequence: Option<u32>,
    pub kind: String,
    pub filename: String,
    pub description: Option<String>,
    pub is_primary: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct FilingManifest {
    pub filing: FilingIdentity,
    #[serde(default)]
    pub documents: Vec<Document>,
    #[serde(default)]
    pub primary_document: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum FilingLoadError {
    #[error("missing required field: {0}")]
    Missing(String),
    #[error("malformed submission: {0}")]
    Malformed(String),
}

pub fn parse_identity(input: &str) -> Result<FilingIdentity, FilingLoadError> {
    let header = |key: &str| {
        input
            .lines()
            .find_map(|line| line.strip_prefix(key).map(str::trim))
            .filter(|value| !value.is_empty())
            .map(str::to_string)
    };

    let accession = header("ACCESSION NUMBER: ")
        .ok_or_else(|| FilingLoadError::Missing("accession number".to_string()))?;
    let cik = header("CENTRAL INDEX KEY: ");
    let company_name = header("COMPANY CONFORMED NAME: ");
    let form = header("CONFORMED SUBMISSION TYPE: ");
    let period_of_report = header("CONFORMED PERIOD OF REPORT: ");
    let public_document_count =
        header("PUBLIC DOCUMENT COUNT: ").and_then(|value| value.parse::<u32>().ok());

    Ok(FilingIdentity {
        accession,
        cik,
        company_name,
        form,
        period_of_report,
        public_document_count,
    })
}

#[must_use]
pub fn parse_documents(input: &str) -> Vec<Document> {
    let mut documents = Vec::new();
    let mut current: Option<Document> = None;
    for line in input.lines() {
        let trimmed = line.trim();
        if trimmed == "DOCUMENT:" {
            if let Some(document) = current.take() {
                documents.push(document);
            }
            current = Some(Document {
                sequence: None,
                kind: String::new(),
                filename: String::new(),
                description: None,
                is_primary: false,
            });
            continue;
        }
        if let Some(document) = current.as_mut() {
            if let Some(value) = trimmed.strip_prefix("TYPE:") {
                document.kind = value.trim().to_string();
            } else if let Some(value) = trimmed.strip_prefix("SEQUENCE:") {
                document.sequence = value.trim().parse().ok();
            } else if let Some(value) = trimmed.strip_prefix("FILENAME:") {
                document.filename = value.trim().to_string();
            } else if let Some(value) = trimmed.strip_prefix("DESCRIPTION:") {
                document.description = Some(value.trim().to_string());
            }
        }
    }
    if let Some(document) = current.take() {
        documents.push(document);
    }
    documents
}

pub fn load_from_submission(
    input: &str,
) -> Result<(FilingManifest, xbrlkit_receipts::Receipt), FilingLoadError> {
    let filing = parse_identity(input)?;
    let mut documents = parse_documents(input);
    let form = filing.form.clone();
    for document in &mut documents {
        document.is_primary = match (document.sequence, form.as_deref()) {
            (Some(1), _) => true,
            (_, Some(form)) if document.kind.eq_ignore_ascii_case(form) => true,
            _ => false,
        };
    }
    if documents.is_empty() && input.contains("DOCUMENT:") {
        return Err(FilingLoadError::Malformed(
            "no complete document entries".to_string(),
        ));
    }
    let _attachments: Vec<crate::attachments::Attachment> = documents
        .iter()
        .map(|document| crate::attachments::Attachment {
            name: document.filename.clone(),
            kind: document.kind.clone(),
        })
        .collect();
    let primary_document = documents
        .iter()
        .find(|document| document.is_primary)
        .map(|document| document.filename.clone())
        .or_else(|| documents.first().map(|document| document.filename.clone()));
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
    use super::*;

    const SAMPLE: &str = "ACCESSION NUMBER: 0000320193-24-000077\n\
CONFORMED SUBMISSION TYPE: 10-K\n\
PUBLIC DOCUMENT COUNT: 3\n\
CONFORMED PERIOD OF REPORT: 20240928\n\
FILER:\n\
    COMPANY DATA:\n\
        COMPANY CONFORMED NAME: Apple Inc.\n\
        CENTRAL INDEX KEY: 0000320193\n\
\n\
DOCUMENT:\n\
    TYPE: 10-K\n\
    SEQUENCE: 1\n\
    FILENAME: aapl-20240928.htm\n\
    DESCRIPTION: Form 10-K\n\
\n\
DOCUMENT:\n\
    TYPE: EX-21.1\n\
    SEQUENCE: 2\n\
    FILENAME: aapl-20240928ex211.htm\n\
";

    #[test]
    fn parses_real_submission_metadata() {
        let identity = parse_identity(SAMPLE).expect("identity");
        assert_eq!(identity.accession, "0000320193-24-000077");
        assert_eq!(identity.cik.as_deref(), Some("0000320193"));
        assert_eq!(identity.company_name.as_deref(), Some("Apple Inc."));
        assert_eq!(identity.form.as_deref(), Some("10-K"));
        assert_eq!(identity.period_of_report.as_deref(), Some("20240928"));
        assert_eq!(identity.public_document_count, Some(3));
    }

    #[test]
    fn derives_document_inventory_and_primary() {
        let (manifest, receipt) = load_from_submission(SAMPLE).expect("load");
        assert_eq!(manifest.documents.len(), 2);
        assert_eq!(
            manifest.primary_document.as_deref(),
            Some("aapl-20240928.htm")
        );
        assert!(manifest.documents[0].is_primary);
        assert_eq!(manifest.documents[1].kind, "EX-21.1");
        assert_eq!(receipt.kind, "filing.manifest");
        assert_eq!(receipt.subject, "0000320193-24-000077");
    }

    #[test]
    fn missing_accession_is_an_error() {
        assert!(parse_identity("no accession here").is_err());
    }
}
