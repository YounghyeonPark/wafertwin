//! The `winq` dispatcher (work in next queue): a shared tool feeds the
//! downstream tool that has the least work waiting.

use std::collections::BTreeMap;

use serde_json::json;
use wafertwin_core::plugins::{Dispatcher, QueueEntry};
use wafertwin_core::{Bay, EventKind, Layout, Placement, ProductSpec, Registry, Route, Scenario, SimEvent, from_value};
use wafertwin_sim::dispatch::WorkInNextQueue;
use wafertwin_sim::{SimInput, run};

const MONTH_MIN: f64 = 30.0 * 24.0 * 60.0;

/// Products X (A then B) and Y (A then C), released at random (exponential)
/// intervals of 25 min each; A (1 tool) takes 10 min, B and C (1 tool
/// each) 20 min; fixed 1-minute moves; 20 days.
fn simulate(rule: &str) -> Vec<SimEvent> {
    let products: Vec<ProductSpec> = ["X", "Y"]
        .iter()
        .map(|p| {
            from_value(json!({"id": p, "name": p, "route_id": p, "release_dist": "exponential",
                              "wafer_starts_per_month": 25.0 * MONTH_MIN / 25.0}))
            .unwrap()
        })
        .collect();
    let route = |id: &str, last: &str| {
        let steps = json!([
            {"id": format!("{id}1"), "name": "a", "tool_group": "A", "process_time_min": 10.0},
            {"id": format!("{id}2"), "name": "b", "tool_group": last, "process_time_min": 20.0},
        ]);
        (id.to_string(), from_value::<Route>(json!({"id": id, "steps": steps})).unwrap())
    };
    let routes: BTreeMap<String, Route> = [route("X", "B"), route("Y", "C")].into();
    let names = ["A", "B", "C"];
    let groups: Vec<_> = names
        .iter()
        .map(|g| from_value(json!({"id": g, "equipment_type": g, "count": 1, "dispatch_rule": rule})).unwrap())
        .collect();
    let layout = {
        let mut v_ = Layout::default();
        v_.id = "l".into();
        v_.site_id = "s".into();
        v_.bays = names
            .iter()
            .enumerate()
            .map(|(k, g)| {
                let mut v = Bay::default();
                v.id = g.to_string();
                v.x_m = 20.0 * k as f64;
                v.y_m = 0.0;
                v.width_m = 10.0;
                v.length_m = 20.0;
                v.faces = Default::default();
                v
            })
            .collect();
        v_.placements = names
            .iter()
            .map(|g| {
                let mut v = Placement::default();
                v.tool_id = format!("{g}-01");
                v.tool_group = g.to_string();
                v.bay = g.to_string();
                v.x_m = 0.0;
                v.y_m = 0.0;
                v.rotation_deg = 0.0;
                v
            })
            .collect();
        v_.issues = vec![];
        v_
    };
    let scenario = {
        let mut v = Scenario::new("winq");
        v.horizon_h = 480.0;
        v.failures = false;
        v.transport_min = Some(1.0);
        v
    };
    let mut registry = Registry::new();
    wafertwin_sim::register(&mut registry);
    let (equipment, recipes) = (BTreeMap::new(), BTreeMap::new());
    let input = {
        let mut v = SimInput::new(&products, &routes, &groups, &layout, &scenario, &equipment);
        v.recipes = &recipes;
        v
    };
    run(input, &registry).unwrap()
}

/// Mean minutes from release to ship.
fn mean_cycle(events: &[SimEvent]) -> f64 {
    let mut release = BTreeMap::new();
    let mut ct = Vec::new();
    for e in events {
        let lot = e.lot_id.as_deref().unwrap_or_default().to_string();
        match e.kind {
            EventKind::LotRelease => drop(release.insert(lot, e.t)),
            EventKind::LotShip => ct.push(e.t - release[&lot]),
            _ => {}
        }
    }
    ct.iter().sum::<f64>() / ct.len() as f64
}

#[test]
fn winq_picks_the_lot_whose_next_tools_have_the_least_work() {
    let mut q: Vec<QueueEntry> = (0..3).map(|k| QueueEntry::new(format!("L{k}"), k as f64)).collect();
    q[0].next_work_min = 50.0;
    q[1].next_work_min = 10.0;
    q[2].next_work_min = 10.0;
    assert_eq!(WorkInNextQueue.pick(&q, 0.0), 1, "least work, the earlier of equals");
    assert!(WorkInNextQueue.needs_next_work());
}

#[test]
fn winq_keeps_both_downstream_tools_busy() {
    let (fifo, winq) = (simulate("fifo"), simulate("winq"));
    let (a, b) = (mean_cycle(&fifo), mean_cycle(&winq));
    // about 80 -> 72 min
    assert!(b < 0.95 * a, "mean cycle {a:.1} min with fifo, {b:.1} with winq");
    let shipped = |e: &[SimEvent]| e.iter().filter(|e| e.kind == EventKind::LotShip).count() as f64;
    assert!(shipped(&winq) >= 0.99 * shipped(&fifo));
}
