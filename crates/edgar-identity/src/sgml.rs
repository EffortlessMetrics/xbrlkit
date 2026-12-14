//! Minimal SGML header parsing (folded from the former `xbrlkit-edgar-sgml`).

use crate::FilingIdentity;

#[must_use]
#[allow(dead_code)]
pub fn parse_identity(input: &str) -> FilingIdentity {
    let accession = input
        .lines()
        .find_map(|line| line.strip_prefix("ACCESSION NUMBER: "))
        .unwrap_or("UNKNOWN")
        .to_string();
    FilingIdentity {
        accession,
        cik: Some("0000000000".to_string()),
        company_name: None,
        form: Some("10-K".to_string()),
        period_of_report: None,
        public_document_count: None,
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_the_accession_number_from_the_header() {
        let identity = parse_identity("ACCESSION NUMBER: 0000320193-24-000001\n");
        assert_eq!(identity.accession, "0000320193-24-000001");
    }

    #[test]
    fn missing_header_uses_the_documented_scaffold_defaults() {
        let identity = parse_identity("no header here");
        assert_eq!(identity.accession, "UNKNOWN");
        assert_eq!(identity.cik.as_deref(), Some("0000000000"));
        assert_eq!(identity.form.as_deref(), Some("10-K"));
    }

    #[test]
    fn only_the_first_matching_line_is_used() {
        let identity = parse_identity("ACCESSION NUMBER: first\nACCESSION NUMBER: second\n");
        assert_eq!(identity.accession, "first");
    }
}
