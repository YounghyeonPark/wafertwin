//! A failure averted by a maintenance (ADR 0007) ends its precursor drift at
//! the maintenance; labels count to it until then.

use std::collections::BTreeMap;

use serde_json::json;
use wafertwin_core::{EquipmentType, EventKind, SimEvent, from_value};
use wafertwin_sensors::{Context, Sampling, readings};

fn state(t: f64, s: &str) -> SimEvent {
    let mut e = SimEvent::new(t, EventKind::ToolState);
    e.tool_id = Some("E-01".into());
    e.state = Some(s.into());
    e
}

fn tool_event(t: f64, kind: EventKind, value: Option<f64>) -> SimEvent {
    let mut e = SimEvent::new(t, kind);
    e.tool_id = Some("E-01".into());
    e.value = value;
    e
}

#[test]
fn drift_ends_at_the_maintenance() {
    let eq: EquipmentType = from_value(json!({"id": "E", "name": "E", "footprint_m": [1.0, 1.0],
        "sensors": [{"id": "x", "name": "x", "unit": "u", "level": {"IDLE": 100.0, "PM": 0.0},
                     "drift_to_failure": 10.0}]}))
    .unwrap();
    // maintenance at 600 averts a failure due at 720; the next one comes at 1200
    let events = vec![
        state(0.0, "IDLE"),
        tool_event(600.0, EventKind::PredictiveMaintenance, Some(120.0)),
        state(600.0, "PM"),
        state(660.0, "IDLE"),
        tool_event(1200.0, EventKind::Failure, None),
        state(1200.0, "DOWN"),
        state(1300.0, "IDLE"),
    ];
    let tools: BTreeMap<String, &EquipmentType> = [("E-01".to_string(), &eq)].into();
    let sampling = {
        let mut v = Sampling::default();
        v.period_min = 10.0;
        v
    };
    let (rows, _) = readings(&events, &tools, &sampling, &Context::default()).unwrap();
    let at = |t: f64| rows.iter().find(|r| r.t == t).unwrap();
    // 12 h window: drift 10 x (1 - minutes to failure / 720)
    let drift = |m: f64| 100.0 + 10.0 * (1.0 - m / 720.0);
    assert_eq!(at(500.0).minutes_to_failure, Some(220.0));
    assert!((at(500.0).value - drift(220.0)).abs() < 1e-6);
    assert_eq!(at(630.0).value, 0.0, "PM level, no drift");
    // after the maintenance the drift belongs to the failure at 1200
    assert_eq!(at(700.0).minutes_to_failure, Some(500.0));
    assert!((at(700.0).value - drift(500.0)).abs() < 1e-6);
    assert_eq!(at(1300.0).minutes_to_failure, None);
}
