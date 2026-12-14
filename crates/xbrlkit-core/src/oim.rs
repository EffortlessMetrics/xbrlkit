//! OIM-aligned JSON projection (folded from the former `xbrlkit-oim-normalize`).

use serde_json::json;
use xbrlkit_report_types::CanonicalReport;

#[must_use]
pub fn to_json_value(report: &CanonicalReport) -> serde_json::Value {
    json!({
      "members": report.members,
      "facts": report.facts,
      "findings": report.findings,
    })
}
