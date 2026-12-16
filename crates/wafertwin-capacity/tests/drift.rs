//! Drift-based PM plans (ADR 0009) count against a tool's uptime.

use serde_json::json;
use wafertwin_capacity::pm_uptime;
use wafertwin_core::{EquipmentType, from_value};

#[test]
fn a_drift_based_pm_costs_its_duration_once_per_drift_interval() {
    // 0.02 a day halved by APC reaches 0.04 after 4 days: a 2 h PM every 98 h
    let eq: EquipmentType = from_value(json!({"id": "E", "name": "E", "footprint_m": [1.0, 1.0],
        "drift": {"rework_per_day": 0.02, "apc": 0.5},
        "pm": [{"name": "clean", "at_drift": 0.04, "duration_h": 2.0}]}))
    .unwrap();
    assert!((pm_uptime(&eq) - (1.0 - 2.0 / 98.0)).abs() < 1e-12);
}
