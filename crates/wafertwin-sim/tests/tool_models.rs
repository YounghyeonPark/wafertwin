//! Tools with a model of their own (`EquipmentType::tools`).

use std::collections::BTreeMap;

use serde_json::{Value, json};
use wafertwin_core::{EquipmentType, EventKind, Layout, ProductSpec, Registry, Route, Scenario, SimEvent, from_value};
use wafertwin_sim::{SimError, SimInput, run};

/// Three tools failing every 40 h (2 h to repair), a PM of 1 h a week, for
/// 300 days, two lots a day; `tools` goes into their type.
fn simulate(tools: Value) -> Result<Vec<SimEvent>, SimError> {
    let products: Vec<ProductSpec> =
        vec![from_value(json!({"id": "P", "name": "P", "route_id": "R", "wafer_starts_per_month": 1500.0})).unwrap()];
    let route: Route = from_value(json!({"id": "R", "steps": [
        {"id": "a", "name": "a", "tool_group": "A", "process_time_min": 50.0}
    ]}))
    .unwrap();
    let eq: EquipmentType = from_value(json!({
        "id": "A", "name": "A", "footprint_m": [2.0, 3.0], "mtbf_h": 40.0, "mttr_h": 2.0,
        "pm": [{"name": "week", "every_h": 168.0, "duration_h": 1.0}], "tools": tools,
    }))
    .unwrap();
    let equipment = BTreeMap::from([("A".to_string(), eq)]);
    let groups = vec![from_value(json!({"id": "A", "equipment_type": "A", "count": 3})).unwrap()];
    let scenario = Scenario::new("own").with(|s| {
        s.horizon_h = 24.0 * 300.0;
        s.transport_min = Some(1.0);
    });
    let mut registry = Registry::new();
    wafertwin_sim::register(&mut registry);
    let routes = BTreeMap::from([("R".to_string(), route)]);
    let layout = Layout::default();
    run(SimInput::new(&products, &routes, &groups, &layout, &scenario, &equipment), &registry)
}

/// Times of one tool's events of a kind.
fn times(events: &[SimEvent], tool: &str, kind: EventKind) -> Vec<f64> {
    events.iter().filter(|e| e.kind == kind && e.tool_id.as_deref() == Some(tool)).map(|e| e.t).collect()
}

/// Starts of its PMs.
fn pms(events: &[SimEvent], tool: &str) -> usize {
    events.iter().filter(|e| e.tool_id.as_deref() == Some(tool) && e.state.as_deref() == Some("PM")).count()
}

#[test]
fn a_model_like_the_type_changes_nothing() {
    let plain = simulate(json!({})).unwrap();
    assert_eq!(simulate(json!({"A-02": {}})).unwrap(), plain);
    assert_eq!(simulate(json!({"A-02": {"mtbf_h": 40.0, "mttr_h": 2.0}})).unwrap(), plain);
}

#[test]
fn a_tool_fails_and_is_maintained_by_its_own_model() {
    let plain = simulate(json!({})).unwrap();
    let own = json!({"A-02": {"mtbf_h": 10.0, "pm": [{"name": "day", "every_h": 24.0, "duration_h": 1.0}]}});
    let events = simulate(own).unwrap();
    let failures = |e: &[SimEvent], t: &str| times(e, t, EventKind::Failure).len() as f64;
    // up 10 h, down 2: 7,200 h / 12
    let n = failures(&events, "A-02");
    assert!((n - 600.0).abs() < 75.0, "{n}");
    assert!((failures(&plain, "A-02") - 171.0).abs() < 40.0);
    assert!(pms(&events, "A-02") > 250 && pms(&plain, "A-02") < 45);
    // the first failure is the same draw, four times as soon
    let first = |e: &[SimEvent]| times(e, "A-02", EventKind::Failure)[0];
    assert!((first(&events) * 4.0 - first(&plain)).abs() < 1e-6);
    // the others fail as before
    let of = |e: &[SimEvent], t: &str| times(e, t, EventKind::Failure).into_iter().take(5).collect::<Vec<_>>();
    for t in ["A-01", "A-03"] {
        assert_eq!(of(&events, t), of(&plain, t));
        assert_eq!(pms(&events, t), pms(&plain, t));
    }
}

#[test]
fn a_model_of_a_tool_not_in_the_line_is_refused() {
    match simulate(json!({"A-04": {"mtbf_h": 10.0}})) {
        Err(SimError::UnknownTool { equipment_type, tool }) => {
            assert_eq!((equipment_type, tool), ("A".into(), "A-04".into()))
        }
        other => panic!("{:?}", other.map(|e| e.len())),
    }
}
