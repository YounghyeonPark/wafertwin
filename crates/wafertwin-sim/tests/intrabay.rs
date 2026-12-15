//! Intrabay rails: lots ride from the bay's port to a tool's load port and back.

use std::collections::BTreeMap;

use serde_json::json;
use wafertwin_core::{
    AmhsGraph, Bay, EventKind, Layout, Placement, ProductSpec, Registry, Route, Scenario, SimEvent, ToolGroup,
    from_value,
};
use wafertwin_sim::{SimError, SimInput, run};

const MONTH_MIN: f64 = 30.0 * 24.0 * 60.0;

/// Groups A and B, one tool each in bays 100 m apart; route A, B of 10 min a
/// step; a lot every 30 min for 2 days; speed 1 m/s.
fn setup() -> (Vec<ProductSpec>, BTreeMap<String, Route>, Vec<ToolGroup>, Layout) {
    let products = vec![
        from_value(json!({"id": "P", "name": "P", "route_id": "R", "wafer_starts_per_month": 25.0 * MONTH_MIN / 30.0}))
            .unwrap(),
    ];
    let steps: Vec<_> = ["A", "B"]
        .iter()
        .enumerate()
        .map(|(k, g)| json!({"id": format!("s{k}"), "name": "s", "tool_group": g, "process_time_min": 10.0}))
        .collect();
    let routes = [("R".to_string(), from_value(json!({"id": "R", "steps": steps})).unwrap())].into();
    let groups =
        ["A", "B"].iter().map(|g| from_value(json!({"id": g, "equipment_type": g, "count": 1})).unwrap()).collect();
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
    let place = |tool: &str, group: &str, x: f64, y: f64| {
        let mut v = Placement::default();
        v.tool_id = tool.into();
        v.tool_group = group.into();
        v.bay = group.into();
        v.x_m = x;
        v.y_m = y;
        v.rotation_deg = 90.0;
        v
    };
    let layout = {
        let mut v = Layout::default();
        v.id = "l".into();
        v.site_id = "s".into();
        v.bays = vec![bay("A", 0.0), bay("B", 100.0)];
        v.placements = vec![place("A-01", "A", 1.5, 8.5), place("B-01", "B", 101.5, 2.5)];
        v.issues = vec![];
        v
    };
    (products, routes, groups, layout)
}

fn simulate(rails: &AmhsGraph) -> Result<Vec<SimEvent>, SimError> {
    let (products, routes, groups, layout) = setup();
    let scenario = {
        let mut v = Scenario::new("intrabay");
        v.horizon_h = 48.0;
        v.failures = false;
        v
    };
    let mut registry = Registry::new();
    wafertwin_sim::register(&mut registry);
    let (equipment, recipes) = (BTreeMap::new(), BTreeMap::new());
    let input = {
        let mut v = SimInput::new(&products, &routes, &groups, &layout, &scenario, &equipment);
        v.amhs = Some(rails);
        v.recipes = &recipes;
        v
    };
    run(input, &registry)
}

fn rails(intrabay: bool) -> AmhsGraph {
    let (_, _, groups, layout) = setup();
    let base = wafertwin_amhs::build_loop(&layout, 1.0, 2);
    if intrabay { wafertwin_amhs::add_intrabay(&base, &layout, &groups, &BTreeMap::new()).graph } else { base }
}

fn times(events: &[SimEvent], kind: EventKind) -> Vec<f64> {
    events.iter().filter(|e| e.kind == kind).map(|e| e.t).collect()
}

#[test]
fn a_job_starts_when_its_lots_reach_the_load_port() {
    let plain = simulate(&rails(false)).unwrap();
    let events = simulate(&rails(true)).unwrap();
    // A-01: port (5, 0) -> 1.5 m to the aisle at x 6.5 -> 8.5 m up -> 3.5 m across to the tool's face (x 3)
    let to_a = 1.0 + (1.5 + 8.5 + 3.5) / 60.0;
    let state = |tool: &str, s: &str| -> Vec<f64> {
        events
            .iter()
            .filter(|e| {
                e.kind == EventKind::ToolState && e.tool_id.as_deref() == Some(tool) && e.state.as_deref() == Some(s)
            })
            .map(|e| e.t)
            .collect()
    };
    let track_in: Vec<f64> = events
        .iter()
        .filter(|e| e.kind == EventKind::TrackIn && e.tool_id.as_deref() == Some("A-01"))
        .map(|e| e.t)
        .collect();
    assert!(!track_in.is_empty());
    assert_eq!(state("A-01", "LOAD"), track_in);
    for (t, p) in track_in.iter().zip(state("A-01", "PROD")) {
        assert!((p - t - to_a).abs() < 1e-9, "PROD at {p}, track-in at {t}");
    }
    // without intrabay rails a job starts at once and no tool is ever LOAD
    assert!(plain.iter().all(|e| e.state.as_deref() != Some("LOAD")));
    // moves are longer by the way out to the bay's port, as long as the way in
    let first = |ev: &[SimEvent]| {
        let s = times(ev, EventKind::MoveStart);
        let e = times(ev, EventKind::MoveEnd);
        // the second move of the first lot: from A to B
        e[1] - s[1]
    };
    assert!((first(&events) - first(&plain) - to_a).abs() < 1e-9);
    // everything takes longer, the same lots ship
    assert_eq!(times(&events, EventKind::LotShip).len(), times(&plain, EventKind::LotShip).len());
}

#[test]
fn a_load_port_off_the_rails_is_an_error() {
    let mut g = rails(true);
    g.edges.retain(|e| e.dst != "tool-B-01");
    let err = simulate(&g).unwrap_err();
    assert!(matches!(err, SimError::NoIntrabayPath { .. }), "{err}");
}

/// With intrabay rails and `vehicles` of each bay's own, a lot every `every` min.
fn simulate_ib(vehicles: u32, every: f64) -> Vec<SimEvent> {
    let (_, routes, groups, layout) = setup();
    let products = vec![
        from_value(
            json!({"id": "P", "name": "P", "route_id": "R", "wafer_starts_per_month": 25.0 * MONTH_MIN / every}),
        )
        .unwrap(),
    ];
    let scenario = {
        let mut v = Scenario::new("intrabay");
        v.horizon_h = 48.0;
        v.failures = false;
        v.intrabay_vehicles = vehicles;
        v
    };
    let mut registry = Registry::new();
    wafertwin_sim::register(&mut registry);
    let (equipment, recipes) = (BTreeMap::new(), BTreeMap::new());
    let rails = rails(true);
    let input = {
        let mut v = SimInput::new(&products, &routes, &groups, &layout, &scenario, &equipment);
        v.amhs = Some(&rails);
        v.recipes = &recipes;
        v
    };
    run(input, &registry).unwrap()
}

fn ships(events: &[SimEvent]) -> Vec<(String, f64)> {
    let mut v: Vec<(String, f64)> = events
        .iter()
        .filter(|e| e.kind == EventKind::LotShip)
        .map(|e| (e.lot_id.as_deref().unwrap().to_string(), e.t))
        .collect();
    v.sort_by(|a, b| a.0.cmp(&b.0));
    v
}

#[test]
fn a_free_intrabay_vehicle_takes_as_long_as_riding_without_one() {
    // one lot at a time per bay: the vehicle waits nowhere. A lot ships from
    // B's load port (no stocker, so no ride out), and B's vehicle drives
    // empty from there to the bay's port (~3.2 m at 1 m/s) for the next one
    let riding = simulate(&rails(true)).unwrap();
    let events = simulate_ib(1, 30.0);
    let (a, b) = (ships(&riding), ships(&events));
    assert!(a.len() > 80);
    assert_eq!(a.len(), b.len());
    assert_eq!(a[0].1, b[0].1, "the first lot finds both vehicles at their ports");
    let back = wafertwin_amhs::travel_path_m(&rails(true), "tool-B-01", "port-B") / 60.0;
    assert!((back - 3.2 / 60.0).abs() < 0.01 / 60.0, "{back}");
    for ((lot, t), (_, u)) in a.iter().zip(&b).skip(1) {
        assert!((u - t - back).abs() < 1e-9, "{lot}: {t} vs {u}");
    }
    // a ride in at both steps and a ride out at A, none waiting
    let rides: Vec<&SimEvent> = events.iter().filter(|e| e.kind == EventKind::IntrabayMove).collect();
    let tracked = events.iter().filter(|e| e.kind == EventKind::TrackIn).count();
    let out_of_a =
        events.iter().filter(|e| e.kind == EventKind::TrackOut && e.tool_id.as_deref() == Some("A-01")).count();
    assert!(rides.len() + 1 >= tracked + out_of_a && rides.len() <= tracked + out_of_a, "{} rides", rides.len());
    assert!(rides.iter().all(|e| e.value == Some(0.0)));
    assert!(rides.iter().all(|e| e.vehicle_id.as_deref().is_some_and(|v| v.starts_with("IB-"))));
}

#[test]
fn a_busy_bay_waits_for_its_vehicle() {
    // a lot every 12 min on 10-min steps: rides in and out overlap
    let one = simulate_ib(1, 12.0);
    let three = simulate_ib(3, 12.0);
    let waited = |ev: &[SimEvent]| -> f64 {
        ev.iter().filter(|e| e.kind == EventKind::IntrabayMove).map(|e| e.value.unwrap()).sum()
    };
    assert!(waited(&one) > 0.0);
    assert!(waited(&three) < waited(&one));
    // the mean ship time: the same lots are released
    let mean_ct = |ev: &[SimEvent]| {
        let s = ships(ev);
        s.iter().map(|x| x.1).sum::<f64>() / s.len() as f64
    };
    assert!(mean_ct(&one) > mean_ct(&three));
}

#[test]
fn intrabay_vehicles_do_not_go_with_delivery_to_the_tool_bay() {
    let mut s = Scenario::new("s");
    s.intrabay_vehicles = 2;
    s.deliver_to_tool_bay = true;
    let err = from_value::<Scenario>(serde_json::to_value(&s).unwrap()).unwrap_err().to_string();
    assert!(err.contains("intrabay_vehicles"), "{err}");
}
