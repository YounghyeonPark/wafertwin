//! LTL dedication: a step runs on the tool that ran an earlier step.

use std::collections::BTreeMap;

use serde_json::{Value, json};
use wafertwin_core::{EquipmentType, EventKind, Layout, ProductSpec, Registry, Route, Scenario, SimEvent, from_value};
use wafertwin_sim::{SimInput, run};

const MONTH_MIN: f64 = 30.0 * 24.0 * 60.0;

/// P (a lot every 20 min): L1 on group L (3 tools, 20 min), M on group M (one
/// tool, 5 min), L2 on L (20 min). `l1` and `l2` go into the litho steps.
fn simulate(l1: Value, l2: Value, failures: bool) -> Vec<SimEvent> {
    let products: Vec<ProductSpec> = vec![
        from_value(json!({"id": "P", "name": "P", "route_id": "R", "wafer_starts_per_month": 25.0 * MONTH_MIN / 20.0}))
            .unwrap(),
    ];
    let step = |id: &str, group: &str, min: f64, extra: &Value| {
        let mut s = json!({"id": id, "name": id, "tool_group": group, "process_time_min": min});
        s.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        s
    };
    let route: Route = from_value(json!({"id": "R", "steps": [
        step("L1", "L", 20.0, &l1), step("M", "M", 5.0, &json!({})), step("L2", "L", 20.0, &l2)
    ]}))
    .unwrap();
    let routes: BTreeMap<String, Route> = [("R".to_string(), route)].into();
    let equipment: BTreeMap<String, EquipmentType> = [(
        "L".to_string(),
        from_value(json!({"id": "L", "name": "L", "footprint_m": [2.0, 3.0], "mtbf_h": 20.0, "mttr_h": 2.0})).unwrap(),
    )]
    .into();
    let groups = [("L", 3), ("M", 1)]
        .iter()
        .map(|(g, n)| from_value(json!({"id": g, "equipment_type": g, "count": n})).unwrap())
        .collect::<Vec<_>>();
    let layout = Layout { id: "l".into(), site_id: "s".into(), bays: vec![], placements: vec![], issues: vec![] };
    let scenario =
        Scenario { horizon_h: 24.0 * 10.0, failures, transport_min: Some(1.0), ..Scenario::new("dedication") };
    let mut registry = Registry::new();
    wafertwin_sim::dispatch::register(&mut registry);
    let input = SimInput {
        products: &products,
        routes: &routes,
        tool_groups: &groups,
        layout: &layout,
        scenario: &scenario,
        amhs: None,
        equipment: &equipment,
        recipes: &BTreeMap::new(),
    };
    run(input, &registry).unwrap()
}

/// Tool of each lot's track-ins at `step`.
fn tools_at<'a>(events: &'a [SimEvent], step: &str) -> BTreeMap<&'a str, &'a str> {
    events
        .iter()
        .filter(|e| e.kind == EventKind::TrackIn && e.step_id.as_deref() == Some(step))
        .map(|e| (e.lot_id.as_deref().unwrap(), e.tool_id.as_deref().unwrap()))
        .collect()
}

fn mean_cycle_time(events: &[SimEvent]) -> f64 {
    let release: BTreeMap<&str, f64> = events
        .iter()
        .filter(|e| e.kind == EventKind::LotRelease)
        .map(|e| (e.lot_id.as_deref().unwrap(), e.t))
        .collect();
    let ct: Vec<f64> = events
        .iter()
        .filter(|e| e.kind == EventKind::LotShip)
        .map(|e| e.t - release[e.lot_id.as_deref().unwrap()])
        .collect();
    ct.iter().sum::<f64>() / ct.len() as f64
}

#[test]
fn a_dedicated_step_runs_on_the_tool_of_its_earlier_step() {
    for failures in [false, true] {
        let events = simulate(json!({}), json!({"dedicated_to": "L1"}), failures);
        let (l1, l2) = (tools_at(&events, "L1"), tools_at(&events, "L2"));
        assert!(l2.len() > 600, "{} lots ran L2", l2.len());
        for (lot, tool) in &l2 {
            assert_eq!(l1[lot], *tool, "{lot}");
        }
        // all three tools are used
        assert_eq!(l2.values().collect::<std::collections::BTreeSet<_>>().len(), 3);
    }
    // without dedication some lots change tools, and wait less
    let free = simulate(json!({}), json!({}), true);
    let (l1, l2) = (tools_at(&free, "L1"), tools_at(&free, "L2"));
    assert!(l2.iter().any(|(lot, tool)| l1[lot] != *tool));
    let dedicated = simulate(json!({}), json!({"dedicated_to": "L1"}), true);
    assert!(mean_cycle_time(&dedicated) > mean_cycle_time(&free));
}

#[test]
fn a_lot_that_skipped_the_earlier_step_runs_anywhere() {
    let events = simulate(json!({"sampling_probability": 0.5}), json!({"dedicated_to": "L1"}), false);
    let (l1, l2) = (tools_at(&events, "L1"), tools_at(&events, "L2"));
    let skipped: Vec<&&str> = l2.keys().filter(|lot| !l1.contains_key(*lot)).collect();
    assert!(skipped.len() > 100);
    for (lot, tool) in &l2 {
        if let Some(t) = l1.get(lot) {
            assert_eq!(t, tool, "{lot}");
        }
    }
}

#[test]
fn routes_check_the_dedicated_step() {
    let route = |steps: Value| from_value::<Route>(json!({"id": "R", "steps": steps}));
    let s = |id: &str, group: &str, extra: Value| {
        let mut s = json!({"id": id, "name": id, "tool_group": group, "process_time_min": 1.0});
        s.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        s
    };
    assert!(route(json!([s("A", "L", json!({})), s("B", "L", json!({"dedicated_to": "A"}))])).is_ok());
    for steps in [
        json!([s("A", "L", json!({"dedicated_to": "B"})), s("B", "L", json!({}))]), // a later step
        json!([s("A", "L", json!({"dedicated_to": "A"}))]),                         // itself
        json!([s("A", "M", json!({})), s("B", "L", json!({"dedicated_to": "A"}))]), // another group
        json!([s("A", "L", json!({})), s("B", "L", json!({"dedicated_to": "X"}))]), // unknown
    ] {
        assert!(route(steps.clone()).is_err(), "{steps}");
    }
}
