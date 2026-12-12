//! Vehicle contention: moves wait for one of the AMHS graph's vehicles.

use std::collections::BTreeMap;

use serde_json::json;
use wafertwin_core::{
    AmhsGraph, Bay, EventKind, Layout, Placement, ProductSpec, Registry, Route, Scenario, SimEvent, from_value,
};
use wafertwin_sim::{SimError, SimInput, run};

const MONTH_MIN: f64 = 30.0 * 24.0 * 60.0;

/// Groups A (bay A at x 0) and B (bay B at x 100 m), 2 tools each; route
/// A, B, A, B of 10 min a step; a lot every 8 min; 3 days.
fn simulate(vehicles: Option<u32>, amhs: bool) -> Result<Vec<SimEvent>, SimError> {
    let products: Vec<ProductSpec> = vec![
        from_value(json!({"id": "P", "name": "P", "route_id": "R", "wafer_starts_per_month": 25.0 * MONTH_MIN / 8.0}))
            .unwrap(),
    ];
    let steps: Vec<_> = ["A", "B", "A", "B"]
        .iter()
        .enumerate()
        .map(|(k, g)| json!({"id": format!("s{k}"), "name": "s", "tool_group": g, "process_time_min": 10.0}))
        .collect();
    let routes: BTreeMap<String, Route> =
        [("R".to_string(), from_value(json!({"id": "R", "steps": steps})).unwrap())].into();
    let groups: Vec<_> =
        ["A", "B"].iter().map(|g| from_value(json!({"id": g, "equipment_type": g, "count": 2})).unwrap()).collect();
    let bay = |id: &str, x: f64| Bay { id: id.into(), x_m: x, y_m: 0.0, width_m: 10.0, length_m: 20.0 };
    let place = |tool: &str, group: &str| Placement {
        tool_id: tool.into(),
        tool_group: group.into(),
        bay: group.into(),
        x_m: 0.0,
        y_m: 0.0,
        rotation_deg: 0.0,
    };
    let layout = Layout {
        id: "l".into(),
        site_id: "s".into(),
        bays: vec![bay("A", 0.0), bay("B", 100.0)],
        placements: vec![place("A-01", "A"), place("A-02", "A"), place("B-01", "B"), place("B-02", "B")],
        issues: vec![],
    };
    let rails: AmhsGraph = wafertwin_amhs::build_loop(&layout, 1.0, vehicles.unwrap_or(10));
    let scenario = Scenario {
        horizon_h: 72.0,
        failures: false,
        vehicle_contention: vehicles.is_some(),
        ..Scenario::new("vehicles")
    };
    let mut registry = Registry::new();
    wafertwin_sim::register(&mut registry);
    let (equipment, recipes) = (BTreeMap::new(), BTreeMap::new());
    let input = SimInput {
        products: &products,
        routes: &routes,
        tool_groups: &groups,
        layout: &layout,
        scenario: &scenario,
        amhs: amhs.then_some(&rails),
        equipment: &equipment,
        recipes: &recipes,
    };
    run(input, &registry)
}

fn of(events: &[SimEvent], kind: EventKind) -> Vec<&SimEvent> {
    events.iter().filter(|e| e.kind == kind).collect()
}

/// Minutes from each lot's move request to its loading.
fn waits(events: &[SimEvent]) -> Vec<f64> {
    let mut asked: BTreeMap<&str, f64> = BTreeMap::new();
    let mut out = Vec::new();
    for e in events {
        let lot = e.lot_id.as_deref().unwrap_or_default();
        match e.kind {
            EventKind::MoveRequest => {
                asked.insert(lot, e.t);
            }
            EventKind::MoveStart => out.push(e.t - asked.remove(lot).expect("a request before each move")),
            _ => {}
        }
    }
    out
}

#[test]
fn with_vehicles_to_spare_a_lot_waits_only_for_the_empty_run() {
    let plain = simulate(None, true).unwrap();
    assert!(of(&plain, EventKind::MoveRequest).is_empty());
    assert!(plain.iter().all(|e| e.vehicle_id.is_none()));

    let events = simulate(Some(50), true).unwrap();
    let starts = of(&events, EventKind::MoveStart);
    assert_eq!(starts.len(), of(&events, EventKind::MoveRequest).len());
    for (w, s) in waits(&events).iter().zip(&starts) {
        assert!((w - s.value.unwrap()).abs() < 1e-9, "waited {w}, drove {:?}", s.value);
        assert!(s.vehicle_id.is_some());
    }
    // some vehicle had to come from the other bay
    assert!(starts.iter().any(|s| s.value.unwrap() > 1.0));
    let shipped = |ev: &[SimEvent]| of(ev, EventKind::LotShip).len();
    assert!(shipped(&events).abs_diff(shipped(&plain)) <= 3, "{} vs {}", shipped(&events), shipped(&plain));
}

#[test]
fn one_vehicle_carries_one_lot_at_a_time_and_lots_queue_for_it() {
    let events = simulate(Some(1), true).unwrap();
    let mut busy_until = f64::NEG_INFINITY;
    for e in &events {
        match e.kind {
            EventKind::MoveStart => {
                assert_eq!(e.vehicle_id.as_deref(), Some("V001"));
                // it drove empty to the lot after its last delivery
                assert!(e.t - e.value.unwrap() >= busy_until - 1e-9, "{} < {busy_until}", e.t);
                busy_until = f64::INFINITY;
            }
            EventKind::MoveEnd => {
                assert_eq!(e.vehicle_id.as_deref(), Some("V001"));
                busy_until = e.t;
            }
            _ => {}
        }
    }
    let (spare, one) = (waits(&simulate(Some(50), true).unwrap()), waits(&events));
    let mean = |w: &[f64]| w.iter().sum::<f64>() / w.len() as f64;
    assert!(mean(&one) > 10.0 * mean(&spare), "{} vs {}", mean(&one), mean(&spare));
    assert!(of(&events, EventKind::LotShip).len() < of(&simulate(Some(50), true).unwrap(), EventKind::LotShip).len());
}

#[test]
fn vehicle_contention_needs_vehicles() {
    assert_eq!(simulate(Some(1), false).unwrap_err(), SimError::NoVehicles);
    assert_eq!(simulate(Some(0), true).unwrap_err(), SimError::NoVehicles);
}
