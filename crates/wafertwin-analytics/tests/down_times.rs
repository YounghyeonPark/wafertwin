//! `down_times`: mean repair and PM hours per key from an event stream.

use std::collections::BTreeMap;

use serde_json::json;
use wafertwin_analytics::down_times;
use wafertwin_core::{EquipmentType, EventKind, Layout, ProductSpec, Registry, Route, Scenario, SimEvent, from_value};
use wafertwin_sim::{SimInput, run};

fn ev(t_h: f64, tool: &str, kind: EventKind, state: Option<&str>) -> SimEvent {
    SimEvent::new(t_h * 60.0, kind).with(|e| {
        e.tool_id = Some(tool.into());
        e.state = state.map(Into::into);
    })
}

#[test]
fn repairs_and_pms_are_timed_and_predictive_ones_left_out() {
    use EventKind::{Failure, PredictiveMaintenance, Repair, ToolState};
    let events = [
        ev(0.0, "T-1", ToolState, Some("IDLE")),
        ev(10.0, "T-1", Failure, None),
        ev(10.0, "T-1", ToolState, Some("DOWN")),
        ev(13.0, "T-1", Repair, None),
        ev(13.0, "T-1", ToolState, Some("IDLE")),
        // two PMs back to back: 2 h and 1 h
        ev(20.0, "T-1", ToolState, Some("PM")),
        ev(22.0, "T-1", ToolState, Some("PM")),
        ev(23.0, "T-1", ToolState, Some("IDLE")),
        // a maintenance after a condition alarm: not a PM
        ev(30.0, "T-1", PredictiveMaintenance, None),
        ev(30.0, "T-1", ToolState, Some("PM")),
        ev(35.0, "T-1", ToolState, Some("IDLE")),
        ev(0.0, "T-2", ToolState, Some("IDLE")),
        ev(5.0, "T-2", Failure, None),
        ev(6.0, "T-2", Repair, None),
        // a PM running at the end is not counted
        ev(40.0, "T-2", ToolState, Some("PM")),
        ev(0.0, "U-1", ToolState, Some("IDLE")),
    ];
    let d = down_times(&events, None).unwrap();
    assert_eq!(d.len(), 2);
    let t = &d[0];
    assert_eq!((t.key.as_str(), t.tools, t.repairs, t.mttr_h, t.pms, t.pm_h), ("T", 2, 2, Some(2.0), 2, Some(1.5)));
    let u = &d[1];
    assert_eq!((u.key.as_str(), u.tools, u.repairs, u.mttr_h, u.pms, u.pm_h), ("U", 1, 0, None, 0, None));
    let map = BTreeMap::from([("T-1".to_string(), "X".to_string())]);
    assert!(down_times(&events, Some(&map)).is_err(), "T-2 is not mapped");
}

#[test]
fn the_simulators_repair_and_pm_times_come_back() {
    let products: Vec<ProductSpec> =
        vec![from_value(json!({"id": "P", "name": "P", "route_id": "A", "wafer_starts_per_month": 40000.0})).unwrap()];
    let route: Route = from_value(json!({"id": "A", "steps": [
        {"id": "A-1", "name": "process", "tool_group": "T", "process_time_min": 30.0}
    ]}))
    .unwrap();
    let routes = BTreeMap::from([("A".to_string(), route)]);
    let eq: EquipmentType = from_value(json!({"id": "T", "name": "T", "footprint_m": [2.0, 3.0],
        "mtbf_h": 50.0, "mttr_h": 4.0, "pm": [{"name": "pm", "every_h": 24.0, "duration_h": 1.5}]}))
    .unwrap();
    let equipment = BTreeMap::from([("T".to_string(), eq)]);
    let groups = vec![from_value(json!({"id": "T", "equipment_type": "T", "count": 4})).unwrap()];
    let layout = {
        let mut v = Layout::default();
        v.id = "l".into();
        v.site_id = "s".into();
        v
    };
    let scenario = {
        let mut v = Scenario::new("down");
        v.horizon_h = 24.0 * 120.0;
        v.transport_min = Some(1.0);
        v
    };
    let mut registry = Registry::new();
    wafertwin_sim::dispatch::register(&mut registry);
    let events = run(SimInput::new(&products, &routes, &groups, &layout, &scenario, &equipment), &registry).unwrap();
    let d = &down_times(&events, None).unwrap()[0];
    // repairs: lognormal with mean 4 h; PMs: 1.5 h each (a failure during a PM waits for its end)
    assert!(d.repairs > 150, "{d:?}");
    assert!((d.mttr_h.unwrap() - 4.0).abs() < 0.6, "{d:?}");
    assert!(d.pms > 400 && (d.pm_h.unwrap() - 1.5).abs() < 1e-9, "{d:?}");
}
