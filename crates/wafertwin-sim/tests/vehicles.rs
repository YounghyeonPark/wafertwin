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
    simulate_with(vehicles, amhs, None)
}

/// [`simulate`], with a stocker at `stocker` m.
fn simulate_with(vehicles: Option<u32>, amhs: bool, stocker: Option<f64>) -> Result<Vec<SimEvent>, SimError> {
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
    let bay = |id: &str, x: f64| {
        let mut v = Bay::default();
        v.id = id.into();
        v.x_m = x;
        v.y_m = 0.0;
        v.width_m = 10.0;
        v.length_m = 20.0;
        v.faces = Default::default();
        v
    };
    let place = |tool: &str, group: &str| {
        let mut v = Placement::default();
        v.tool_id = tool.into();
        v.tool_group = group.into();
        v.bay = group.into();
        v.x_m = 0.0;
        v.y_m = 0.0;
        v.rotation_deg = 0.0;
        v
    };
    let layout = {
        let mut v = Layout::default();
        v.id = "l".into();
        v.site_id = "s".into();
        v.bays = vec![bay("A", 0.0), bay("B", 100.0)];
        v.placements = vec![place("A-01", "A"), place("A-02", "A"), place("B-01", "B"), place("B-02", "B")];
        v.issues = vec![];
        v
    };
    let mut rails: AmhsGraph = wafertwin_amhs::build_loop(&layout, 1.0, vehicles.unwrap_or(10));
    if let Some(x) = stocker {
        rails = wafertwin_amhs::add_stocker(&rails, "STK", x).unwrap();
    }
    let scenario = {
        let mut v = Scenario::new("vehicles");
        v.horizon_h = 72.0;
        v.failures = false;
        v.vehicle_contention = vehicles.is_some();
        v
    };
    let mut registry = Registry::new();
    wafertwin_sim::register(&mut registry);
    let (equipment, recipes) = (BTreeMap::new(), BTreeMap::new());
    let input = {
        let mut v = SimInput::new(&products, &routes, &groups, &layout, &scenario, &equipment);
        v.amhs = amhs.then_some(&rails);
        v.recipes = &recipes;
        v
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

#[test]
fn lots_start_and_ship_at_the_stocker() {
    for vehicles in [None, Some(2)] {
        let events = simulate_with(vehicles, true, Some(-20.0)).unwrap();
        let starts = of(&events, EventKind::MoveStart);
        assert!(starts.iter().all(|e| e.location.as_deref() != Some("__start__")));
        // every lot leaves the stocker first and ships right as it gets back there
        let first: BTreeMap<&str, &str> =
            starts.iter().rev().map(|e| (e.lot_id.as_deref().unwrap(), e.location.as_deref().unwrap())).collect();
        assert!(first.values().all(|&at| at == "STK"), "{vehicles:?}");
        let ships = of(&events, EventKind::LotShip);
        assert!(ships.len() > 100);
        for s in &ships {
            let end =
                events.iter().rfind(|e| e.kind == EventKind::MoveEnd && e.lot_id == s.lot_id && e.t <= s.t).unwrap();
            assert_eq!((end.location.as_deref(), end.t), (Some("STK"), s.t));
        }
        // with vehicles they drive empty to the stocker too: no jumps
        if vehicles.is_some() {
            assert!(starts.iter().any(|e| e.location.as_deref() == Some("STK") && e.value.unwrap() > 1.0));
        }
    }
    // the moves from and to the stocker lengthen the cycle time
    let ct = |ev: &[SimEvent]| {
        let rel: BTreeMap<_, _> = of(ev, EventKind::LotRelease).iter().map(|e| (e.lot_id.clone(), e.t)).collect();
        let cts: Vec<f64> = of(ev, EventKind::LotShip).iter().map(|e| e.t - rel[&e.lot_id]).collect();
        cts.iter().sum::<f64>() / cts.len() as f64
    };
    assert!(ct(&simulate_with(None, true, Some(-20.0)).unwrap()) > ct(&simulate(None, true).unwrap()));
}
