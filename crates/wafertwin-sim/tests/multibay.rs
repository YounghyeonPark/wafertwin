//! A tool group standing in two bays: its queue is in the bay of its last
//! placement, but a lot a tool ran leaves from the tool's own bay.

use std::collections::{BTreeMap, HashMap};

use serde_json::json;
use wafertwin_core::{
    AmhsGraph, Bay, EventKind, Layout, Placement, ProductSpec, Registry, Route, Scenario, SimEvent, ToolGroup,
    from_value,
};
use wafertwin_sim::{SimInput, run};

const MONTH_MIN: f64 = 30.0 * 24.0 * 60.0;

/// Group A: A-01 in bay X, A-02 in bay A (its last placement: the group's
/// bay); group B in bay B. Route A, B; 20 min a step, a lot every 12 min.
fn setup() -> (Vec<ProductSpec>, BTreeMap<String, Route>, Vec<ToolGroup>, Layout) {
    let products = vec![
        from_value(json!({"id": "P", "name": "P", "route_id": "R", "wafer_starts_per_month": 25.0 * MONTH_MIN / 12.0}))
            .unwrap(),
    ];
    let steps: Vec<_> = ["A", "B"]
        .iter()
        .enumerate()
        .map(|(k, g)| json!({"id": format!("s{k}"), "name": "s", "tool_group": g, "process_time_min": 20.0}))
        .collect();
    let routes = [("R".to_string(), from_value(json!({"id": "R", "steps": steps})).unwrap())].into();
    let groups = [("A", 2), ("B", 2)]
        .iter()
        .map(|(g, n)| from_value(json!({"id": g, "equipment_type": g, "count": n})).unwrap())
        .collect();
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
    let place = |tool: &str, group: &str, bay: &str, x: f64| {
        let mut v = Placement::default();
        v.tool_id = tool.into();
        v.tool_group = group.into();
        v.bay = bay.into();
        v.x_m = x;
        v.y_m = 8.5;
        v.rotation_deg = 90.0;
        v
    };
    let layout = {
        let mut v = Layout::default();
        v.id = "l".into();
        v.site_id = "s".into();
        v.bays = vec![bay("A", 0.0), bay("X", 50.0), bay("B", 100.0)];
        v.placements = vec![
            place("A-01", "A", "X", 51.5),
            place("A-02", "A", "A", 1.5),
            place("B-01", "B", "B", 101.5),
            place("B-02", "B", "B", 101.5),
        ];
        v.issues = vec![];
        v
    };
    (products, routes, groups, layout)
}

fn simulate(intrabay: bool, vehicles: bool) -> Vec<SimEvent> {
    simulate_with(intrabay, vehicles, false)
}

fn simulate_with(intrabay: bool, vehicles: bool, to_bay: bool) -> Vec<SimEvent> {
    simulate_free(intrabay, vehicles, to_bay, false)
}

/// With `free`, lots go to the bay of a free tool (`send_to_free_tool`).
fn simulate_free(intrabay: bool, vehicles: bool, to_bay: bool, free: bool) -> Vec<SimEvent> {
    simulate_opts(intrabay, vehicles, to_bay, free, false, false)
}

/// With `pre`, lots are bound to a tool at their move's start
/// (`pre_dispatch`); with `failing`, group A's tools fail (MTBF 10 h, MTTR 2 h).
fn simulate_opts(intrabay: bool, vehicles: bool, to_bay: bool, free: bool, pre: bool, failing: bool) -> Vec<SimEvent> {
    let (products, routes, groups, layout) = setup();
    let base: AmhsGraph = wafertwin_amhs::build_loop(&layout, 1.0, 2);
    let rails =
        if intrabay { wafertwin_amhs::add_intrabay(&base, &layout, &groups, &BTreeMap::new()).graph } else { base };
    let scenario = {
        let mut v = Scenario::new("multibay");
        v.horizon_h = 48.0;
        v.failures = false;
        v.vehicle_contention = vehicles;
        v.deliver_to_tool_bay = to_bay;
        v.send_to_free_tool = free;
        v.pre_dispatch = pre;
        v.failures = failing;
        v
    };
    let mut registry = Registry::new();
    wafertwin_sim::register(&mut registry);
    let recipes = BTreeMap::new();
    let equipment: BTreeMap<String, wafertwin_core::EquipmentType> = if failing {
        let eq = json!({"id": "A", "name": "A", "footprint_m": [2.0, 2.0], "mtbf_h": 10.0, "mttr_h": 2.0});
        [("A".to_string(), from_value(eq).unwrap())].into()
    } else {
        BTreeMap::new()
    };
    let input = {
        let mut v = SimInput::new(&products, &routes, &groups, &layout, &scenario, &equipment);
        v.amhs = Some(&rails);
        v.recipes = &recipes;
        v
    };
    run(input, &registry).unwrap()
}

#[test]
fn a_lot_leaves_from_the_bay_of_the_tool_that_ran_it() {
    for (intrabay, vehicles) in [(false, false), (true, false), (false, true), (true, true)] {
        let events = simulate(intrabay, vehicles);
        let mut ran_on: HashMap<&str, &str> = HashMap::new();
        let mut from: HashMap<&str, usize> = HashMap::new();
        for e in &events {
            let lot = e.lot_id.as_deref().unwrap_or("");
            match e.kind {
                EventKind::TrackOut => drop(ran_on.insert(lot, e.tool_id.as_deref().unwrap())),
                EventKind::MoveStart if !lot.is_empty() => {
                    let at = e.location.as_deref().unwrap();
                    // lots enter group A's queue in bay A, whichever tool runs them
                    let want = match ran_on.remove(lot) {
                        None => "__start__",
                        Some("A-01") => "X",
                        Some("A-02") => "A",
                        Some(_) => "B",
                    };
                    assert_eq!(at, want, "{lot} at {} ({intrabay}, {vehicles})", e.t);
                    *from.entry(want).or_default() += 1;
                }
                EventKind::MoveEnd if !lot.is_empty() => {
                    let to = e.location.as_deref().unwrap();
                    assert!(to == "A" || to == "B", "{lot} moved to {to}: queues are in the groups' bays");
                }
                _ => {}
            }
        }
        assert!(from.get("X").copied().unwrap_or(0) > 20, "{from:?}");
        assert!(from.get("A").copied().unwrap_or(0) > 20, "{from:?}");
    }
}

#[test]
fn a_lot_for_a_tool_in_another_bay_rides_there_after_track_in() {
    for (intrabay, vehicles) in [(false, false), (true, false), (false, true), (true, true)] {
        let events = simulate_with(intrabay, vehicles, true);
        let mut track_in: HashMap<&str, (f64, &str)> = HashMap::new();
        let mut moved: HashMap<&str, f64> = HashMap::new();
        let (mut far, mut near) = (0, 0);
        for e in &events {
            let lot = e.lot_id.as_deref().unwrap_or("");
            match e.kind {
                EventKind::TrackIn => drop(track_in.insert(lot, (e.t, e.tool_id.as_deref().unwrap()))),
                EventKind::MoveStart if track_in.contains_key(lot) => {
                    let (_, tool) = track_in[lot];
                    assert_eq!(tool, "A-01", "only lots for the tool in bay X move while tracked in");
                    assert_eq!(e.location.as_deref(), Some("A"), "{lot} leaves from its group's bay");
                    if vehicles {
                        assert!(e.vehicle_id.is_some(), "{lot} rides a vehicle");
                    }
                }
                EventKind::MoveEnd if track_in.contains_key(lot) => {
                    assert_eq!(e.location.as_deref(), Some("X"), "{lot} goes to the tool's bay");
                    moved.insert(lot, e.t);
                }
                EventKind::TrackOut => {
                    let (t_in, tool) = track_in.remove(lot).unwrap();
                    if tool == "A-01" {
                        // processed only after it got to bay X
                        let at = moved.remove(lot).unwrap_or_else(|| panic!("{lot} never got to bay X"));
                        assert!(at > t_in && e.t >= at + 20.0 - 1e-9, "{lot}: in {t_in}, there {at}, out {}", e.t);
                        far += 1;
                    } else {
                        assert!(!moved.contains_key(lot));
                        near += 1;
                    }
                }
                _ => {}
            }
        }
        assert!(far > 20 && near > 20, "{far} {near} ({intrabay}, {vehicles})");
    }
}

#[test]
fn the_far_tool_loads_until_its_lots_are_there() {
    let events = simulate_with(true, true, false);
    let plain = events.iter().filter(|e| e.kind == EventKind::TrackOut).count();
    let events = simulate_with(true, true, true);
    let delivered = events.iter().filter(|e| e.kind == EventKind::TrackOut).count();
    // the vehicle leg costs time at A-01, little output at 25 % load
    assert!(delivered + 10 >= plain, "{delivered} vs {plain}");
    let states: Vec<(f64, &str)> = events
        .iter()
        .filter(|e| e.kind == EventKind::ToolState && e.tool_id.as_deref() == Some("A-01"))
        .map(|e| (e.t, e.state.as_deref().unwrap()))
        .collect();
    let ins: Vec<f64> = events
        .iter()
        .filter(|e| e.kind == EventKind::TrackIn && e.tool_id.as_deref() == Some("A-01"))
        .map(|e| e.t)
        .collect();
    for t in ins {
        let k = states.iter().rposition(|s| s.0 == t).expect("a state change at the track-in");
        assert_eq!(states[k].1, "LOAD");
        assert_eq!(states[k + 1].1, "PROD", "{:?}", &states[k..k + 2]);
    }
}

#[test]
fn a_lot_goes_to_the_bay_of_a_free_tool() {
    for (intrabay, vehicles) in [(false, false), (true, false), (false, true), (true, true)] {
        let after = simulate_with(intrabay, vehicles, true);
        let events = simulate_free(intrabay, vehicles, true, true);
        let mut queued_at: HashMap<&str, &str> = HashMap::new();
        let mut track_in: HashMap<&str, &str> = HashMap::new();
        let (mut in_x, mut rides) = (0, 0);
        for e in &events {
            let lot = e.lot_id.as_deref().unwrap_or("");
            match e.kind {
                EventKind::Queue => drop(queued_at.insert(lot, e.location.as_deref().unwrap())),
                EventKind::TrackIn => {
                    let tool = e.tool_id.as_deref().unwrap();
                    track_in.insert(lot, tool);
                    if tool == "A-01" && queued_at.get(lot) == Some(&"X") {
                        in_x += 1;
                    }
                }
                EventKind::MoveStart if track_in.contains_key(lot) => {
                    // a ride after track-in: only to a tool in another bay than the lot's
                    let from = e.location.as_deref().unwrap();
                    let tool = track_in[lot];
                    assert!(from == "A" && tool == "A-01" || from == "X" && tool == "A-02", "{lot} {from} {tool}");
                    rides += 1;
                }
                EventKind::TrackOut => drop(track_in.remove(lot)),
                _ => {}
            }
        }
        // most lots for A-01 queue in its bay: far fewer moves than riding on after track-in
        assert!(in_x > 20, "{in_x} ({intrabay}, {vehicles})");
        let moves = |ev: &[SimEvent]| ev.iter().filter(|e| e.kind == EventKind::MoveStart).count();
        assert!(moves(&events) + in_x / 2 < moves(&after), "{} vs {} ({rides} rides)", moves(&events), moves(&after));
        let out = |ev: &[SimEvent]| ev.iter().filter(|e| e.kind == EventKind::LotShip).count();
        assert!(out(&events) + 2 >= out(&after));
    }
}

/// Per lot of group A: the bay it queued in and the tool it ran on, and the
/// lots that rode on after their track-in.
fn runs_of_a(events: &[SimEvent]) -> (Vec<(String, String)>, usize) {
    let mut queued_at: HashMap<&str, &str> = HashMap::new();
    let mut tracked: HashMap<&str, ()> = HashMap::new();
    let (mut runs, mut rides) = (Vec::new(), 0);
    for e in events {
        let lot = e.lot_id.as_deref().unwrap_or("");
        match e.kind {
            EventKind::Queue => drop(queued_at.insert(lot, e.location.as_deref().unwrap())),
            EventKind::TrackIn => {
                let tool = e.tool_id.as_deref().unwrap();
                if tool.starts_with("A-") {
                    runs.push((queued_at[lot].to_string(), tool.to_string()));
                    tracked.insert(lot, ());
                }
            }
            EventKind::MoveStart if tracked.contains_key(lot) => rides += 1,
            EventKind::TrackOut => drop(tracked.remove(lot)),
            _ => {}
        }
    }
    (runs, rides)
}

#[test]
fn a_pre_dispatched_lot_goes_to_its_tool_and_runs_there() {
    for (intrabay, vehicles) in [(false, false), (true, false), (false, true), (true, true)] {
        let after = simulate_with(intrabay, vehicles, true);
        let events = simulate_opts(intrabay, vehicles, true, false, true, false);
        let (runs, rides) = runs_of_a(&events);
        // no ride after track-in: each lot waits in the bay of the tool it is bound to
        assert_eq!(rides, 0, "({intrabay}, {vehicles})");
        assert!(runs.iter().all(|(bay, tool)| (bay == "X") == (tool == "A-01")), "({intrabay}, {vehicles})");
        let in_x = runs.iter().filter(|(bay, _)| bay == "X").count();
        assert!(in_x > 40, "{in_x} lots in X ({intrabay}, {vehicles})");
        let moves = |ev: &[SimEvent]| ev.iter().filter(|e| e.kind == EventKind::MoveStart).count();
        assert!(moves(&events) + in_x / 2 < moves(&after), "{} vs {}", moves(&events), moves(&after));
        let out = |ev: &[SimEvent]| ev.iter().filter(|e| e.kind == EventKind::LotShip).count();
        assert!(out(&events) + 2 >= out(&after), "{} vs {}", out(&events), out(&after));
    }
}

#[test]
fn a_failing_tool_lets_its_lots_go() {
    let events = simulate_opts(false, false, true, false, true, true);
    let (runs, rides) = runs_of_a(&events);
    assert!(events.iter().any(|e| e.kind == EventKind::Failure));
    // lots bound to a tool that failed run on the other one, riding to it
    assert!(rides > 0);
    assert!(runs.iter().any(|(bay, tool)| (bay == "X") != (tool == "A-01")));
    let out = |ev: &[SimEvent]| ev.iter().filter(|e| e.kind == EventKind::LotShip).count();
    let unbound = simulate_opts(false, false, true, false, false, true);
    assert!(out(&events) + 10 >= out(&unbound), "{} vs {}", out(&events), out(&unbound));
}

#[test]
fn pre_dispatch_needs_delivery_to_the_tool_bay_and_not_free_tools() {
    let mut s = Scenario::new("s");
    s.pre_dispatch = true;
    let check = |s: &Scenario| wafertwin_core::from_value::<Scenario>(serde_json::to_value(s).unwrap());
    assert!(check(&s).unwrap_err().to_string().contains("deliver_to_tool_bay"));
    s.deliver_to_tool_bay = true;
    assert!(check(&s).is_ok());
    s.send_to_free_tool = true;
    assert!(check(&s).unwrap_err().to_string().contains("send_to_free_tool"));
}

#[test]
fn sending_to_a_free_tool_needs_delivery_to_the_tool_bay() {
    let mut s = Scenario::new("s");
    s.send_to_free_tool = true;
    let err = wafertwin_core::from_value::<Scenario>(serde_json::to_value(&s).unwrap()).unwrap_err().to_string();
    assert!(err.contains("deliver_to_tool_bay"), "{err}");
}
