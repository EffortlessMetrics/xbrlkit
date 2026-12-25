//! Export orchestration (folded from the former `xbrlkit-export-run`).

use anyhow::Context as _;
use serde_json::json;
use std::io::Write;
use xbrlkit_receipts::{Receipt, RunResult};
use xbrlkit_report_types::CanonicalReport;

/// The report as a JSON object with its `members`, `facts` and `findings`.
///
/// This is a direct dump of [`CanonicalReport`], not xBRL-JSON or any other
/// OIM format. `context_ref` and `unit_ref` are ids of the source document, and
/// the report does not hold what they define: read entities, periods and
/// measures from [`InlineDocument`](xbrlkit_inline::InlineDocument) or
/// [`parse_contexts`](xbrlkit_contexts::parse_contexts).
#[must_use]
pub fn to_json_value(report: &CanonicalReport) -> serde_json::Value {
    json!({
      "members": report.members,
      "facts": report.facts,
      "findings": report.findings,
    })
}

/// Serialize the report to a JSON string; see [`to_json_value`] for its content.
///
/// The receipt records only that the export completed.
///
/// # Errors
/// Returns an error when the projection cannot be serialized. Callers must not
/// assume serialization is infallible, and must not silently substitute empty
/// output for a failure.
pub fn export_json(report: &CanonicalReport) -> anyhow::Result<(String, Receipt)> {
    let json = serde_json::to_string_pretty(&to_json_value(report))
        .context("serializing canonical report projection")?;
    let receipt = Receipt::new("export.report", "canonical-report", RunResult::Success);
    Ok((json, receipt))
}

/// Write the report as pretty JSON to `writer`; see [`to_json_value`] for its
/// content.
///
/// Writer failures (broken pipe, full disk, failing sink) are propagated: the
/// caller must be able to distinguish a completed export from a partial one.
///
/// # Errors
/// Returns an error when serialization or any write fails. For a failed write,
/// `error.downcast_ref::<std::io::Error>()` returns the writer's own error.
pub fn export_json_to<W: Write>(
    report: &CanonicalReport,
    mut writer: W,
) -> anyhow::Result<Receipt> {
    // `io::Error::from` unwraps the writer's error from serde_json's.
    serde_json::to_writer_pretty(&mut writer, &to_json_value(report))
        .map_err(std::io::Error::from)
        .context("writing canonical report projection")?;
    writer
        .flush()
        .context("flushing canonical report projection")?;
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
    fn export_json_to_propagates_writer_failure() -> anyhow::Result<()> {
        let error = export_json_to(&report(), FailingWriter { budget: 4 })
            .err()
            .context("a failing writer must fail the export")?;
        anyhow::ensure!(
            error
                .to_string()
                .contains("writing canonical report projection"),
            "unexpected error: {error}"
        );
        assert_writer_error(&error)?;

        Ok(())
    }

    fn assert_writer_error(error: &anyhow::Error) -> anyhow::Result<()> {
        let cause = error
            .downcast_ref::<std::io::Error>()
            .context("the io::Error is the cause")?;
        anyhow::ensure!(cause.kind() == std::io::ErrorKind::BrokenPipe);
        anyhow::ensure!(cause.to_string() == "destination closed");

        Ok(())
    }

    #[test]
    fn export_json_to_propagates_flush_failure() -> anyhow::Result<()> {
        struct FailingFlush;
        impl Write for FailingFlush {
            fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
                Ok(buf.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                FailingWriter { budget: 0 }.write(b"x").map(|_| ())
            }
        }
        let error = export_json_to(&report(), FailingFlush)
            .err()
            .context("flush fails")?;
        anyhow::ensure!(error.to_string().contains("flushing"), "{error}");
        assert_writer_error(&error)?;

        Ok(())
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
