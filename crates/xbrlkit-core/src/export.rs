//! Export orchestration (folded from the former `xbrlkit-export-run`).

use crate::oim::to_json_value;
use xbrlkit_receipts::{Receipt, RunResult};
use xbrlkit_report_types::CanonicalReport;

#[must_use]
pub fn export_json(report: &CanonicalReport) -> (String, Receipt) {
    let json = serde_json::to_string_pretty(&to_json_value(report))
        .expect("canonical report serialization should succeed");
    let receipt = Receipt::new("export.report", "canonical-report", RunResult::Success);
    (json, receipt)
}
