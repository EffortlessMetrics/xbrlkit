//! Filing ingestion (folded into the public facade from the former
//! `xbrlkit-edgar` private scaffolding).

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Attachment {
    pub name: String,
    pub kind: String,
}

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
        input.lines().find_map(|line| {
            let trimmed = line.trim();
            let trimmed = trimmed
                .strip_prefix("<SEC-HEADER>")
                .unwrap_or(trimmed)
                .trim();
            let value = trimmed.strip_prefix(key)?.trim();
            (!value.is_empty()).then(|| value.to_string())
        })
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
        if trimmed.eq_ignore_ascii_case("<DOCUMENT>") || trimmed.eq_ignore_ascii_case("DOCUMENT:") {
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
        if trimmed.eq_ignore_ascii_case("</DOCUMENT>") {
            if let Some(document) = current.take()
                && !document.filename.is_empty()
            {
                documents.push(document);
            }
            continue;
        }
        if let Some(document) = current.as_mut() {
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
    let _attachments: Vec<Attachment> = documents
        .iter()
        .map(|document| Attachment {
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
