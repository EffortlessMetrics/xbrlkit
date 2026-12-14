//! Filing load use case (folded from the former `xbrlkit-filing-load`).

use crate::attachments::{Attachment, FilingManifest, build_manifest};
use crate::sgml::parse_identity;
use xbrlkit_receipts::{Receipt, RunResult};

#[must_use]
pub fn load_from_submission(input: &str) -> (FilingManifest, Receipt) {
    let filing = parse_identity(input);
    let manifest = build_manifest(
        filing.clone(),
        vec![Attachment {
            name: "primary.html".to_string(),
            kind: "primary".to_string(),
        }],
    );
    let receipt = Receipt::new("filing.manifest", filing.accession, RunResult::Success);
    (manifest, receipt)
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn load_produces_the_synthetic_manifest_and_receipt() {
        let (manifest, receipt) = load_from_submission("ACCESSION NUMBER: 0000320193-24-000001\n");
        assert_eq!(manifest.filing.accession, "0000320193-24-000001");
        assert_eq!(manifest.attachments.len(), 1);
        assert_eq!(manifest.attachments[0].name, "primary.html");
        assert_eq!(manifest.attachments[0].kind, "primary");

        assert_eq!(receipt.kind, "filing.manifest");
        assert_eq!(receipt.subject, "0000320193-24-000001");
        assert_eq!(receipt.result, RunResult::Success);
    }
}
