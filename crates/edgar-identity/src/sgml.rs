//! Minimal SGML header parsing (folded from the former `xbrlkit-edgar-sgml`).

use crate::FilingIdentity;

#[must_use]
pub fn parse_identity(input: &str) -> FilingIdentity {
    crate::identity::parse_identity(input).unwrap_or_else(|_| FilingIdentity {
        accession: "UNKNOWN".to_string(),
        cik: None,
        company_name: None,
        form: None,
        period_of_report: None,
        public_document_count: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_the_accession_number_from_indented_headers() {
        let input = "    ACCESSION NUMBER: 0000320193-24-000001\n";
        let identity = parse_identity(input);
        assert_eq!(identity.accession, "0000320193-24-000001");
    }

    #[test]
    fn missing_accession_falls_back_to_unknown() {
        let identity = parse_identity("no accession here");
        assert_eq!(identity.accession, "UNKNOWN");
    }
}
