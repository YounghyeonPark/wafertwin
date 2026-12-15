//! Rail blocking: vehicles drive edge by edge and wait for the ones ahead.

use std::collections::{BTreeMap, HashMap};

use serde_json::json;
use wafertwin_core::{
    Bay, EventKind, Layout, Placement, ProductSpec, RailBlocking, Registry, Route, Scenario, SimEvent, from_value,
};
use wafertwin_sim::{SimError, SimInput, run};

const MONTH_MIN: f64 = 30.0 * 24.0 * 60.0;

/// Groups A (bay at x 0) and B (bay at x 100 m), 2 tools each; route A, B,
/// A, B of 10 min a step; a lot every `every` min; 3 days; 1 m/s. The loop:
/// 100 m front, 2 m down, 100 m back, 2 m up, and 2 m spurs to the ports.
fn simulate(vehicles: u32, spacing: Option<f64>, every: f64) -> Result<Vec<SimEvent>, SimError> {
    simulate_with(
        vehicles,
        spacing.map(|spacing_m| {
            let mut v = RailBlocking::default();
            v.spacing_m = spacing_m;
            v
        }),
        every,
    )
}

fn simulate_with(vehicles: u32, blocking: Option<RailBlocking>, every: f64) -> Result<Vec<SimEvent>, SimError> {
    simulate_accel(vehicles, blocking, every, None)
}

fn simulate_accel(
    vehicles: u32,
    blocking: Option<RailBlocking>,
    every: f64,
    accel: Option<f64>,
) -> Result<Vec<SimEvent>, SimError> {
    let products: Vec<ProductSpec> = vec![
        from_value(
            json!({"id": "P", "name": "P", "route_id": "R", "wafer_starts_per_month": 25.0 * MONTH_MIN / every}),
        )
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
    let mut rails = wafertwin_amhs::build_loop(&layout, 1.0, vehicles);
    rails.vehicle_accel_m_s2 = accel;
    let scenario = {
        let mut v = Scenario::new("blocking");
        v.horizon_h = 72.0;
        v.failures = false;
        v.vehicle_contention = true;
        v.rail_blocking = blocking;
        v
    };
    let mut registry = Registry::new();
    wafertwin_sim::register(&mut registry);
    let (equipment, recipes) = (BTreeMap::new(), BTreeMap::new());
    let input = {
        let mut v = SimInput::new(&products, &routes, &groups, &layout, &scenario, &equipment);
        v.amhs = Some(&rails);
        v.recipes = &recipes;
        v
    };
    run(input, &registry)
}

fn shipped(events: &[SimEvent]) -> HashMap<&str, f64> {
    events.iter().filter(|e| e.kind == EventKind::LotShip).map(|e| (e.lot_id.as_deref().unwrap(), e.t)).collect()
}

fn blocked(events: &[SimEvent]) -> Vec<f64> {
    events.iter().filter(|e| e.kind == EventKind::MoveEnd && e.vehicle_id.is_some()).map(|e| e.value.unwrap()).collect()
}

#[test]
fn with_room_on_the_rail_blocking_changes_nothing() {
    let free = simulate(3, None, 8.0).unwrap();
    let roomy = simulate(3, Some(0.01), 8.0).unwrap();
    let (a, b) = (shipped(&free), shipped(&roomy));
    assert!(a.len() > 300);
    assert_eq!(a.len(), b.len());
    for (lot, t) in &a {
        assert!((b[lot] - t).abs() < 1e-6, "{lot}: {t} vs {}", b[lot]);
    }
    assert!(blocked(&roomy).iter().all(|&m| m == 0.0));
    // without blocking the moves carry no blocked minutes
    assert!(free.iter().all(|e| e.kind != EventKind::MoveEnd || e.value.is_none()));
}

#[test]
fn one_vehicle_per_edge_makes_vehicles_wait_for_each_other() {
    let free = simulate(3, None, 8.0).unwrap();
    // spacing 150 m: every edge holds one vehicle
    let tight = simulate(3, Some(150.0), 8.0).unwrap();
    let waits = blocked(&tight);
    let total: f64 = waits.iter().sum();
    // 50 of 1,863 moves wait, 44 min in all (2 decimals)
    assert_eq!(waits.iter().filter(|&&m| m > 0.0).count(), 50);
    assert!((total - 43.7).abs() < 0.05, "{total} min blocked");
    let mean_ct = |ev: &[SimEvent]| {
        let s = shipped(ev);
        s.values().sum::<f64>() / s.len() as f64
    };
    assert!(mean_ct(&tight) > mean_ct(&free));
}

#[test]
fn acceleration_costs_the_same_with_and_without_blocking() {
    // a light load: at 8 min ties between events a float ulp apart flip
    // decisions, so the two transport models part ways on single lots
    const EVERY: f64 = 20.0;
    let roomy = || {
        let mut v = RailBlocking::default();
        v.spacing_m = 0.01;
        Some(v)
    };
    // 1 m/s, 0.5 m/s²: 1 s more for each trip (empty runs included)
    let base = simulate_accel(3, None, EVERY, None).unwrap();
    let plain = shipped(&base);
    let free = simulate_accel(3, None, EVERY, Some(0.5)).unwrap();
    let rail = simulate_accel(3, roomy(), EVERY, Some(0.5)).unwrap();
    let (a, b) = (shipped(&free), shipped(&rail));
    assert!(a.len() > 100);
    assert_eq!(a.len(), b.len());
    for (lot, t) in &a {
        assert!((b[lot] - t).abs() < 1e-6, "{lot}: {t} vs {}", b[lot]);
    }
    // the three moves between bays and the empty runs before them: 6-8 s a lot
    let late: Vec<f64> = a.iter().map(|(lot, t)| t - plain[lot]).collect();
    assert!(late.iter().all(|&d| d > -1e-9), "never earlier");
    let mean = late.iter().sum::<f64>() / late.len() as f64;
    assert!((mean - 0.1).abs() < 1e-9, "{mean} min later on average");
    assert!(late.iter().all(|&d| d < 8.5 / 60.0));
}

#[test]
fn more_vehicles_more_blocking() {
    let total = |n| blocked(&simulate(n, Some(150.0), 2.0).unwrap()).iter().sum::<f64>();
    assert!(total(8) > total(3));
}

fn on_line(spacing_m: f64) -> Option<RailBlocking> {
    Some({
        let mut v = RailBlocking::default();
        v.spacing_m = spacing_m;
        v.ports_on_line = true;
        v
    })
}

#[test]
fn ports_on_the_line_split_the_handling_but_keep_a_lone_vehicles_times() {
    // one vehicle: nobody behind it, and half + half the handling ends where it did
    let (off, on) = (simulate(1, Some(0.01), 8.0).unwrap(), simulate_with(1, on_line(0.01), 8.0).unwrap());
    let (a, b) = (shipped(&off), shipped(&on));
    assert!(a.len() > 100);
    assert_eq!(a.len(), b.len());
    for (lot, t) in &a {
        assert!((b[lot] - t).abs() < 1e-6, "{lot}: {t} vs {}", b[lot]);
    }
    assert!(blocked(&on).iter().all(|&m| m == 0.0));
}

#[test]
fn a_vehicle_loading_on_the_line_holds_up_the_ones_behind() {
    // room for every vehicle on the rail: only loading on the line blocks
    let off = blocked(&simulate(3, Some(0.01), 8.0).unwrap());
    let on = blocked(&simulate_with(3, on_line(0.01), 8.0).unwrap());
    assert_eq!(off.iter().sum::<f64>(), 0.0);
    // 14 of 1,863 moves wait behind a stop, 4.2 min in all; a stop lasts half a minute
    assert_eq!(on.iter().filter(|&&m| m > 0.0).count(), 14);
    assert!((on.iter().sum::<f64>() - 4.2).abs() < 1e-6);
    assert!(on.iter().all(|&m| m <= 0.5));
    // with 8 vehicles the nearest one is mostly at the lot's bay already: fewer pass a stop
    let more = blocked(&simulate_with(8, on_line(0.01), 8.0).unwrap());
    assert!(more.iter().sum::<f64>() < on.iter().sum::<f64>());
}

#[test]
fn a_second_lane_overtakes_a_vehicle_loading_on_the_line() {
    let lanes = |n| {
        let mut v = on_line(0.01);
        v.as_mut().unwrap().lanes = n;
        blocked(&simulate_with(3, v, 8.0).unwrap())
    };
    let (one, two) = (lanes(1), lanes(2));
    assert!(one.iter().sum::<f64>() > 0.0);
    // two vehicles never load on one edge at once here: nobody waits
    assert_eq!(two.iter().sum::<f64>(), 0.0);
}

#[test]
fn lanes_multiply_an_edges_room() {
    // spacing 150 m: one vehicle an edge, two with two lanes
    let mut v = RailBlocking::default();
    v.spacing_m = 150.0;
    let one = blocked(&simulate_with(3, Some(v.clone()), 8.0).unwrap()).iter().sum::<f64>();
    v.lanes = 2;
    let two = blocked(&simulate_with(3, Some(v), 8.0).unwrap()).iter().sum::<f64>();
    assert!(two < one, "two lanes {two} min, one {one} min");
}

#[test]
fn rail_blocking_needs_vehicle_contention() {
    let products: Vec<ProductSpec> = vec![];
    let routes = BTreeMap::new();
    let layout = {
        let mut v = Layout::default();
        v.id = "l".into();
        v.site_id = "s".into();
        v.bays = vec![];
        v.placements = vec![];
        v.issues = vec![];
        v
    };
    let scenario = {
        let mut v = Scenario::new("x");
        v.rail_blocking = Some(RailBlocking::default());
        v
    };
    let (equipment, recipes) = (BTreeMap::new(), BTreeMap::new());
    let input = {
        let mut v = SimInput::new(&products, &routes, &[], &layout, &scenario, &equipment);
        v.recipes = &recipes;
        v
    };
    let mut registry = Registry::new();
    wafertwin_sim::register(&mut registry);
    assert!(matches!(run(input, &registry), Err(SimError::BlockingWithoutContention)));
}
