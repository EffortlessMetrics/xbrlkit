//! Export orchestration (folded from the former `xbrlkit-export-run`).

use crate::oim::to_json_value;
use std::io::Write;
use xbrlkit_receipts::{Receipt, RunResult};
use xbrlkit_report_types::CanonicalReport;

/// Serialize the report projection to a JSON string.
///
/// # Errors
/// Returns an error when the projection cannot be serialized. Callers must not
/// assume serialization is infallible, and must not silently substitute empty
/// output for a failure.
pub fn export_json(report: &CanonicalReport) -> anyhow::Result<(String, Receipt)> {
    let json = serde_json::to_string_pretty(&to_json_value(report))
        .map_err(|error| anyhow::anyhow!("serializing canonical report projection: {error}"))?;
    let receipt = Receipt::new("export.report", "canonical-report", RunResult::Success);
    Ok((json, receipt))
}

/// Write the report projection as pretty JSON to `writer`.
///
/// Writer failures (broken pipe, full disk, failing sink) are propagated: the
/// caller must be able to distinguish a completed export from a partial one.
///
/// # Errors
/// Returns an error when serialization or any write fails.
pub fn export_json_to<W: Write>(
    report: &CanonicalReport,
    mut writer: W,
) -> anyhow::Result<Receipt> {
    serde_json::to_writer_pretty(&mut writer, &to_json_value(report))
        .map_err(|error| anyhow::anyhow!("writing canonical report projection: {error}"))?;
    writer
        .flush()
        .map_err(|error| anyhow::anyhow!("flushing canonical report projection: {error}"))?;
    Ok(Receipt::new(
        "export.report",
        "canonical-report",
        RunResult::Success,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use xbrlkit_report_types::Fact;

    fn report() -> CanonicalReport {
        CanonicalReport {
            members: vec!["member-a.html".to_string()],
            facts: vec![Fact {
                concept: "us-gaap:Revenue".to_string(),
                context_ref: "ctx-1".to_string(),
                unit_ref: None,
                decimals: None,
                value: "1000".to_string(),
                member: String::new(),
                ..Fact::default()
            }],
            findings: Vec::new(),
        }
    }

    /// Writer that accepts a few bytes and then fails, standing in for a full
    /// disk or a closed pipe.
    struct FailingWriter {
        budget: usize,
    }

    impl Write for FailingWriter {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            if self.budget == 0 {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::BrokenPipe,
                    "destination closed",
                ));
            }
            let written = buf.len().min(self.budget);
            self.budget -= written;
            Ok(written)
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn export_json_writes_a_complete_projection() {
        let (json, receipt) = export_json(&report()).expect("export succeeds");
        assert!(json.contains("us-gaap:Revenue"));
        assert!(json.contains("\"members\""));
        assert_eq!(receipt.subject, "canonical-report");
    }

    #[test]
    fn export_json_to_propagates_writer_failure() {
        let error = export_json_to(&report(), FailingWriter { budget: 4 })
            .expect_err("a failing writer must fail the export");
        assert!(
            error
                .to_string()
                .contains("writing canonical report projection"),
            "unexpected error: {error}"
        );
    }

    #[test]
    fn export_json_to_reports_success_only_after_flush() {
        let mut buffer = Vec::new();
        let receipt = export_json_to(&report(), &mut buffer).expect("export succeeds");
        assert_eq!(receipt.result, RunResult::Success);
        let parsed: serde_json::Value =
            serde_json::from_slice(&buffer).expect("output is valid JSON");
        assert_eq!(parsed["facts"][0]["concept"], "us-gaap:Revenue");
    }
}
