//! Filing manifest and attachment inventory (folded from the former
//! `xbrlkit-edgar-attachments`).

use crate::FilingIdentity;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Attachment {
    pub name: String,
    pub kind: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct FilingManifest {
    pub filing: FilingIdentity,
    #[serde(default)]
    pub attachments: Vec<Attachment>,
}

#[must_use]
pub fn build_manifest(filing: FilingIdentity, attachments: Vec<Attachment>) -> FilingManifest {
    FilingManifest {
        filing,
        attachments,
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_manifest_preserves_the_filing_and_attachments() {
        let filing = FilingIdentity {
            accession: "0000320193-24-000001".to_string(),
            cik: "0000320193".to_string(),
            form: "10-K".to_string(),
        };
        let manifest = build_manifest(
            filing.clone(),
            vec![Attachment {
                name: "primary.html".to_string(),
                kind: "primary".to_string(),
            }],
        );
        assert_eq!(manifest.filing, filing);
        assert_eq!(manifest.attachments.len(), 1);
    }
}
