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
    let (products, routes, groups, layout) = setup();
    let base: AmhsGraph = wafertwin_amhs::build_loop(&layout, 1.0, 2);
    let rails =
        if intrabay { wafertwin_amhs::add_intrabay(&base, &layout, &groups, &BTreeMap::new()).graph } else { base };
    let scenario = {
        let mut v = Scenario::new("multibay");
        v.horizon_h = 48.0;
        v.failures = false;
        v.vehicle_contention = vehicles;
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
