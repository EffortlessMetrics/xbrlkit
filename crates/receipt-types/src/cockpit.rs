//! Cockpit sensor-report projection (folded from the former
//! xbrlkit-cockpit-export package).

//! Cockpit envelope helpers.

use crate::Receipt;

#[must_use]
pub fn to_sensor_report(sensor_id: &str, receipt: &Receipt) -> serde_json::Value {
    serde_json::json!({
      "kind": "sensor.report",
      "version": "v1",
      "subject": receipt.subject,
      "result": format!("{:?}", receipt.result).to_ascii_lowercase(),
      "sensor_id": sensor_id,
      "inner_receipt": receipt,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ArtifactRef, Receipt, RunResult};

    #[test]
    fn sensor_projection_carries_required_contract_fields() {
        let receipt = Receipt::new("scenario.run", "SCN-XK-TEST-001", RunResult::Success);
        let sensor = to_sensor_report("unit-test", &receipt);
        assert_eq!(sensor["kind"], "sensor.report");
        assert_eq!(sensor["version"], "v1");
        assert_eq!(sensor["subject"], "SCN-XK-TEST-001");
        assert_eq!(sensor["result"], "success");
        assert_eq!(sensor["sensor_id"], "unit-test");
        assert_eq!(sensor["inner_receipt"]["kind"], "scenario.run");
        assert_eq!(sensor["inner_receipt"]["result"], "success");
    }

    #[test]
    fn warning_and_error_results_map_to_the_envelope() {
        for (result, expected) in [(RunResult::Warning, "warning"), (RunResult::Error, "error")] {
            let receipt = Receipt::new("scenario.run", "SCN-XK-TEST-002", result);
            let sensor = to_sensor_report("lane", &receipt);
            assert_eq!(sensor["result"], expected);
            assert_eq!(sensor["inner_receipt"]["result"], expected);
        }
    }

    #[test]
    fn populated_receipts_preserve_artifacts_notes_and_null_hashes() {
        let mut receipt = Receipt::new("validation.report", "report-1", RunResult::Warning);
        receipt.artifacts = vec![
            ArtifactRef {
                path: "artifacts/a.json".to_string(),
                sha256: Some("abc123".to_string()),
            },
            ArtifactRef {
                path: "artifacts/b.json".to_string(),
                sha256: None,
            },
        ];
        receipt.notes = vec!["first".to_string(), "second".to_string()];

        let sensor = to_sensor_report("lane", &receipt);
        let inner = &sensor["inner_receipt"];
        assert_eq!(inner["artifacts"][0]["path"], "artifacts/a.json");
        assert_eq!(inner["artifacts"][0]["sha256"], "abc123");
        assert_eq!(inner["artifacts"][1]["path"], "artifacts/b.json");
        assert!(
            inner["artifacts"][1]["sha256"].is_null(),
            "null hash must survive"
        );
        assert_eq!(inner["notes"][0], "first");
        assert_eq!(inner["notes"][1], "second");
    }

    #[test]
    fn receipts_without_collections_deserialize_to_empty_defaults() {
        let minimal = serde_json::json!({
            "kind": "scenario.run",
            "version": "v1",
            "subject": "SCN-XK-TEST-003",
            "result": "success"
        });
        let receipt: Receipt = serde_json::from_value(minimal).expect("minimal receipt");
        assert!(receipt.artifacts.is_empty(), "artifacts default to empty");
        assert!(receipt.notes.is_empty(), "notes default to empty");
        let sensor = to_sensor_report("lane", &receipt);
        assert_eq!(sensor["inner_receipt"]["artifacts"], serde_json::json!([]));
        assert_eq!(sensor["inner_receipt"]["notes"], serde_json::json!([]));
    }
}
