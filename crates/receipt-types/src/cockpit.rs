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
    use crate::{Receipt, RunResult};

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
}
