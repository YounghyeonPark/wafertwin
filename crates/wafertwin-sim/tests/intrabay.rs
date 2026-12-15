//! Intrabay rails: lots ride from the bay's port to a tool's load port and back.

use std::collections::BTreeMap;

use serde_json::json;
use wafertwin_core::{
    AmhsEdge, AmhsGraph, AmhsNode, Bay, EventKind, Layout, NodeKind, Placement, ProductSpec, RailBlocking, Registry,
    Route, Scenario, SimEvent, ToolGroup, from_value,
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
    simulate_blocking(vehicles, every, None)
}

/// Intrabay blocking at `spacing` metres a vehicle, ports on the rail or not.
fn blocking(spacing: f64, on_line: bool) -> Option<RailBlocking> {
    let mut v = RailBlocking::default();
    v.spacing_m = spacing;
    v.ports_on_line = on_line;
    Some(v)
}

fn simulate_blocking(vehicles: u32, every: f64, blocking: Option<RailBlocking>) -> Vec<SimEvent> {
    simulate_bay(vehicles, every, blocking, 1)
}

/// As `simulate_blocking`, with `tools` tools a group along its bay's aisle
/// (the first as in `setup`, the others 3 m apart beyond it).
fn simulate_bay(vehicles: u32, every: f64, blocking: Option<RailBlocking>, tools: u32) -> Vec<SimEvent> {
    simulate_bay_result(vehicles, every, blocking, tools, false, false).unwrap()
}

/// As `simulate_bay`; `on_loop`: the load ports stand on a one-way loop
/// from each bay's port past its tools, 3 m apart (as on SMAT2022 rails),
/// instead of on spurs off a two-way aisle.
fn simulate_bay_result(
    vehicles: u32,
    every: f64,
    blocking: Option<RailBlocking>,
    tools: u32,
    on_loop: bool,
    random: bool,
) -> Result<Vec<SimEvent>, SimError> {
    simulate_bay_lanes(vehicles, every, blocking, tools, on_loop, random, None)
}

/// As `simulate_bay_result`, with `port_lanes` lanes where vehicles load.
fn simulate_bay_lanes(
    vehicles: u32,
    every: f64,
    blocking: Option<RailBlocking>,
    tools: u32,
    on_loop: bool,
    random: bool,
    port_lanes: Option<u32>,
) -> Result<Vec<SimEvent>, SimError> {
    let (_, routes, mut groups, mut layout) = setup();
    for (i, g) in ["A", "B"].iter().enumerate() {
        groups[i] = from_value(json!({"id": g, "equipment_type": g, "count": tools})).unwrap();
        for k in 2..=tools {
            let mut p = layout.placements[i].clone();
            p.tool_id = format!("{g}-{k:02}");
            p.y_m = (p.y_m + 3.0 * f64::from(k - 1)).min(19.0);
            layout.placements.push(p);
        }
    }
    let products = vec![
        from_value(json!({"id": "P", "name": "P", "route_id": "R", "wafer_starts_per_month": 25.0 * MONTH_MIN / every,
                "release_dist": if random { "exponential" } else { "constant" }}))
        .unwrap(),
    ];
    let scenario = {
        let mut v = Scenario::new("intrabay");
        v.horizon_h = 48.0;
        v.failures = false;
        v.intrabay_vehicles = vehicles;
        v.intrabay_blocking = blocking;
        v
    };
    let mut registry = Registry::new();
    wafertwin_sim::register(&mut registry);
    let (equipment, recipes) = (BTreeMap::new(), BTreeMap::new());
    let rails = {
        let mut base = wafertwin_amhs::build_loop(&layout, 1.0, 2);
        if on_loop {
            for g in ["A", "B"] {
                let mut stops = vec![format!("port-{g}")];
                for k in 1..=tools {
                    let id = format!("{g}-{k:02}");
                    let mut n = AmhsNode::default();
                    n.id = format!("tool-{id}");
                    n.kind = NodeKind::Port;
                    n.tool_id = Some(id);
                    stops.push(n.id.clone());
                    base.nodes.push(n);
                }
                stops.push(format!("port-{g}"));
                for w in stops.windows(2) {
                    base.edges.push(AmhsEdge::new(w[0].clone(), w[1].clone(), 3.0));
                }
            }
            base
        } else {
            wafertwin_amhs::add_intrabay(&base, &layout, &groups, &BTreeMap::new()).graph
        }
    };
    let rails = match port_lanes {
        Some(n) => wafertwin_amhs::widen_at_ports(&rails, n),
        None => rails,
    };
    let input = {
        let mut v = SimInput::new(&products, &routes, &groups, &layout, &scenario, &equipment);
        v.amhs = Some(&rails);
        v.recipes = &recipes;
        v
    };
    run(input, &registry)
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

#[test]
fn a_lone_intrabay_vehicle_is_not_blocked() {
    // one vehicle a bay, one lot at a time: edge by edge it takes as long as
    // the free ride, loading on the rail or not (half the handling at each end)
    let free = simulate_ib(1, 30.0);
    for on_line in [false, true] {
        let events = simulate_blocking(1, 30.0, blocking(2.0, on_line));
        let (a, b) = (ships(&free), ships(&events));
        assert_eq!(a.len(), b.len());
        for ((lot, t), (_, u)) in a.iter().zip(&b) {
            assert!((u - t).abs() < 1e-6, "{lot}: {t} vs {u}");
        }
        let arrive: Vec<&SimEvent> = events.iter().filter(|e| e.kind == EventKind::IntrabayArrive).collect();
        let rides = events.iter().filter(|e| e.kind == EventKind::IntrabayMove).count();
        assert!(rides - arrive.len() <= 2, "{rides} rides, {} arrivals", arrive.len());
        assert!(arrive.iter().all(|e| e.value == Some(0.0)));
    }
    // and no arrivals without blocking
    assert!(free.iter().all(|e| e.kind != EventKind::IntrabayArrive));
}

#[test]
fn intrabay_vehicles_wait_for_the_ones_ahead() {
    // three tools and three vehicles a bay, a lot every 4 min, one
    // vehicle an edge and the load ports on the rail: vehicles queue behind
    // each other
    let free = simulate_bay(3, 4.0, None, 3);
    let blocked = simulate_bay(3, 4.0, blocking(20.0, true), 3);
    let minutes: f64 = blocked.iter().filter(|e| e.kind == EventKind::IntrabayArrive).map(|e| e.value.unwrap()).sum();
    assert!(minutes > 0.0, "{minutes}");
    let mean_ct = |ev: &[SimEvent]| {
        let s = ships(ev);
        s.iter().map(|x| x.1).sum::<f64>() / s.len() as f64
    };
    assert!(mean_ct(&blocked) > mean_ct(&free), "{} vs {}", mean_ct(&blocked), mean_ct(&free));
}

#[test]
fn intrabay_blocking_needs_intrabay_vehicles() {
    let mut s = Scenario::new("s");
    s.intrabay_blocking = blocking(2.0, false);
    let err = from_value::<Scenario>(serde_json::to_value(&s).unwrap()).unwrap_err().to_string();
    assert!(err.contains("intrabay_blocking needs intrabay_vehicles"), "{err}");
}

#[test]
fn intrabay_vehicles_load_on_a_loop_past_the_tools() {
    // load ports on a one-way loop (SMAT2022 rails): a vehicle loading at a
    // port stops the ones behind it, up to the loop's end
    for (n, tools, every, spacing) in [(4, 4, 3.0, 1.0), (4, 6, 3.0, 1.0), (3, 4, 3.0, 20.0)] {
        let events = simulate_bay_result(n, every, blocking(spacing, true), tools, true, false).unwrap();
        assert!(ships(&events).len() > 500, "{n} {tools}");
        let blocked: f64 =
            events.iter().filter(|e| e.kind == EventKind::IntrabayArrive).map(|e| e.value.unwrap()).sum();
        assert!(blocked > 0.0, "{n} {tools} {spacing}");
    }
}

/// Intrabay blocking at `spacing` metres, two-way aisles one track.
fn single_track(spacing: f64) -> Option<RailBlocking> {
    let mut v = blocking(spacing, false)?;
    v.single_track = true;
    Some(v)
}

fn blocked_min(events: &[SimEvent]) -> f64 {
    events.iter().filter(|e| e.kind == EventKind::IntrabayArrive).map(|e| e.value.unwrap()).sum()
}

#[test]
fn a_lone_vehicle_on_a_single_track_is_not_held_up() {
    let two_lanes = simulate_blocking(1, 30.0, blocking(2.0, false));
    let one_track = simulate_blocking(1, 30.0, single_track(2.0));
    assert_eq!(ships(&two_lanes), ships(&one_track));
    assert_eq!(blocked_min(&one_track), 0.0);
}

#[test]
fn oncoming_vehicles_wait_for_the_single_track_to_clear() {
    // three tools and vehicles a bay, lots at random: rides in and out cross
    // on the aisle; at 0.5 m a vehicle two lanes hardly ever block, one track does
    let run = |b| simulate_bay_result(3, 5.0, b, 3, false, true).unwrap();
    let (two_lanes, one_track) = (run(blocking(0.5, false)), run(single_track(0.5)));
    let (a, b) = (blocked_min(&two_lanes), blocked_min(&one_track));
    assert!(b > a + 1.0, "two lanes {a} min, one track {b} min");
    assert_eq!(ships(&one_track).len(), ships(&two_lanes).len());
}

#[test]
fn a_second_intrabay_lane_overtakes_a_loading_vehicle() {
    // load ports on a one-way loop: with two lanes the vehicles behind a
    // loading one pass it
    let run = |lanes| {
        let mut b = blocking(1.0, true);
        b.as_mut().unwrap().lanes = lanes;
        simulate_bay_result(4, 3.0, b, 4, true, false).unwrap()
    };
    let (one, two) = (run(1), run(2));
    let (a, b) = (blocked_min(&one), blocked_min(&two));
    assert!(b < a / 2.0, "one lane {a} min, two {b} min");
    assert!(ships(&two).len() >= ships(&one).len());
}

#[test]
fn passing_lanes_at_the_ports_do_what_lanes_everywhere_do() {
    // on the loop vehicles stop only at the load ports: two lanes there
    // give the same rides as two lanes on every edge
    let mut two = blocking(1.0, true);
    two.as_mut().unwrap().lanes = 2;
    let everywhere = simulate_bay_result(4, 3.0, two, 4, true, false).unwrap();
    let at_ports = simulate_bay_lanes(4, 3.0, blocking(1.0, true), 4, true, false, Some(2)).unwrap();
    let one = simulate_bay_result(4, 3.0, blocking(1.0, true), 4, true, false).unwrap();
    let (a, b, c) = (blocked_min(&everywhere), blocked_min(&at_ports), blocked_min(&one));
    assert!(b < c / 2.0, "at the ports {b} min, one lane {c} min");
    assert!(b <= a + 1.0, "at the ports {b} min, everywhere {a} min");
}
