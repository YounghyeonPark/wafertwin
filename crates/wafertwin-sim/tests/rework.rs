//! Rework and critical queue times.

use std::collections::BTreeMap;

use serde_json::{Value, json};
use wafertwin_core::{
    EquipmentType, EventKind, Layout, ProductSpec, Registry, ReleaseDist, Route, Scenario, SimEvent, from_value,
};
use wafertwin_sim::{SimInput, run};

const MONTH_MIN: f64 = 30.0 * 24.0 * 60.0;

/// One product (a lot every hour) on steps A (group G1, 10 min), M (metrology,
/// group M, 5 min) and B (group G2, 10 min), one tool each, 1 min transport.
/// `a` and `m` go into steps A and M.
fn simulate(a: Value, m: Value, seed: u64) -> Vec<SimEvent> {
    let products: Vec<ProductSpec> = vec![
        from_value(json!({"id": "P", "name": "P", "route_id": "R", "wafer_starts_per_month": 25.0 * MONTH_MIN / 60.0}))
            .unwrap(),
    ];
    let step = |id: &str, group: &str, min: f64, extra: &Value| {
        let mut s = json!({"id": id, "name": id, "tool_group": group, "process_time_min": min});
        s.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        s
    };
    let route: Route = from_value(json!({"id": "R", "steps": [
        step("A", "G1", 10.0, &a), step("M", "M", 5.0, &m), step("B", "G2", 10.0, &json!({}))
    ]}))
    .unwrap();
    let routes: BTreeMap<String, Route> = [("R".to_string(), route)].into();
    let equipment: BTreeMap<String, EquipmentType> = BTreeMap::new();
    let groups = ["G1", "M", "G2"]
        .iter()
        .map(|g| from_value(json!({"id": g, "equipment_type": g, "count": 1})).unwrap())
        .collect::<Vec<_>>();
    let layout = Layout { id: "l".into(), site_id: "s".into(), bays: vec![], placements: vec![], issues: vec![] };
    let scenario =
        Scenario { horizon_h: 24.0 * 20.0, seed, failures: false, transport_min: Some(1.0), ..Scenario::new("rework") };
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

fn of(events: &[SimEvent], kind: EventKind) -> Vec<&SimEvent> {
    events.iter().filter(|e| e.kind == kind).collect()
}

fn track_ins(events: &[SimEvent], lot: &str, step: &str) -> usize {
    events
        .iter()
        .filter(|e| {
            e.kind == EventKind::TrackIn && e.lot_id.as_deref() == Some(lot) && e.step_id.as_deref() == Some(step)
        })
        .count()
}

#[test]
fn reworked_lots_run_the_loop_again() {
    let events = simulate(json!({}), json!({"rework_probability": 0.2, "rework_to": "A"}), 0);
    let reworks = of(&events, EventKind::Rework);
    let metrology =
        events.iter().filter(|e| e.kind == EventKind::TrackOut && e.step_id.as_deref() == Some("M")).count();
    // about one in five metrology runs sends the lot back
    let share = reworks.len() as f64 / metrology as f64;
    assert!((0.15..0.25).contains(&share), "{} reworks of {metrology}", reworks.len());
    assert!(reworks.iter().all(|e| e.step_id.as_deref() == Some("M") && e.tool_id.as_deref() == Some("M-01")));
    // every shipped lot ran A and M once more per rework, B once
    let mut per_lot: BTreeMap<&str, usize> = BTreeMap::new();
    for e in &reworks {
        *per_lot.entry(e.lot_id.as_deref().unwrap()).or_default() += 1;
    }
    for ship in of(&events, EventKind::LotShip) {
        let lot = ship.lot_id.as_deref().unwrap();
        let n = per_lot.get(lot).copied().unwrap_or(0);
        assert_eq!(track_ins(&events, lot, "A"), n + 1, "{lot}");
        assert_eq!(track_ins(&events, lot, "M"), n + 1, "{lot}");
        assert_eq!(track_ins(&events, lot, "B"), 1, "{lot}");
    }
    // a rework event comes right after the track-out it follows
    for (i, e) in events.iter().enumerate().filter(|(_, e)| e.kind == EventKind::Rework) {
        let prev = &events[i - 1];
        assert_eq!((prev.kind, prev.lot_id.as_deref(), prev.t), (EventKind::TrackOut, e.lot_id.as_deref(), e.t));
    }
}

#[test]
fn no_rework_changes_nothing() {
    let plain = simulate(json!({}), json!({}), 3);
    assert_eq!(simulate(json!({}), json!({"rework_probability": 0.0, "rework_to": "A"}), 3), plain);
    assert!(of(&plain, EventKind::Rework).is_empty());
    // a generous queue time limit records nothing either
    let limited = simulate(json!({"queue_time_limit": {"to_step": "B", "max_min": 600.0}}), json!({}), 3);
    assert_eq!(limited, plain);
}

#[test]
fn late_track_ins_violate_the_queue_time() {
    // A's track-out to B's track-in takes at least 1 + 5 + 1 min
    let events = simulate(json!({"queue_time_limit": {"to_step": "B", "max_min": 6.0}}), json!({}), 0);
    let violations = of(&events, EventKind::QueueTimeViolation);
    let b_track_ins =
        events.iter().filter(|e| e.kind == EventKind::TrackIn && e.step_id.as_deref() == Some("B")).count();
    assert_eq!(violations.len(), b_track_ins);
    let mut out_a = BTreeMap::new();
    for e in &events {
        let lot = e.lot_id.as_deref();
        match (e.kind, e.step_id.as_deref()) {
            (EventKind::TrackOut, Some("A")) => {
                out_a.insert(lot, e.t);
            }
            (EventKind::QueueTimeViolation, Some("B")) => {
                assert_eq!(e.tool_id.as_deref(), Some("G2-01"));
                assert_eq!(e.value, Some(e.t - (out_a[&lot] + 6.0)), "{e:?}");
                assert!(e.value.unwrap() >= 1.0);
            }
            _ => {}
        }
    }
}

#[test]
fn rework_restarts_the_queue_time() {
    // the window from A to B restarts when a reworked lot runs A again, so
    // only the last pass counts: 7 min without queueing, under the 8 min limit
    let events = simulate(
        json!({"queue_time_limit": {"to_step": "B", "max_min": 8.0}}),
        json!({"rework_probability": 0.3, "rework_to": "A"}),
        1,
    );
    assert!(!of(&events, EventKind::Rework).is_empty());
    assert!(of(&events, EventKind::QueueTimeViolation).is_empty());
}

#[test]
fn routes_check_rework_and_queue_time_steps() {
    let merged = |mut base: Value, extra: &Value| {
        base.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        base
    };
    let route = |a: Value, b: Value| {
        let a = merged(
            json!({"id": "A", "name": "A", "tool_group": "G", "process_time_min": 1.0,
                "rework_probability": 0.1, "rework_to": "A"}),
            &a,
        );
        let b = merged(json!({"id": "B", "name": "B", "tool_group": "G", "process_time_min": 1.0}), &b);
        from_value::<Route>(json!({"id": "R", "steps": [a, b]}))
    };
    assert!(route(json!({}), json!({})).is_ok());
    assert!(route(json!({"queue_time_limit": {"to_step": "B", "max_min": 5.0}}), json!({"rework_to": "A"})).is_ok());
    for (a, b) in [
        (json!({"rework_to": "B"}), json!({})),          // rework forward
        (json!({"rework_to": "X"}), json!({})),          // unknown step
        (json!({"rework_probability": 1.0}), json!({})), // always reworked
        (json!({}), json!({"rework_probability": 0.1})), // no rework_to
        (json!({}), json!({"queue_time_limit": {"to_step": "A", "max_min": 5.0}})), // window backwards
        (json!({"queue_time_limit": {"to_step": "B", "max_min": 0.0}}), json!({})), // empty window
    ] {
        assert!(route(a.clone(), b.clone()).is_err(), "{a} {b}");
    }
}

#[test]
fn rework_loops_add_expected_visits() {
    let route: Route = from_value(json!({"id": "R", "steps": [
        {"id": "A", "name": "A", "tool_group": "G", "process_time_min": 1.0},
        {"id": "M", "name": "M", "tool_group": "M", "process_time_min": 1.0, "rework_probability": 0.2, "rework_to": "A"},
        {"id": "B", "name": "B", "tool_group": "G", "process_time_min": 1.0, "rework_probability": 0.5, "rework_to": "B"},
    ]}))
    .unwrap();
    assert_eq!(route.visits(), vec![1.25, 1.25, 2.0]);
}

/// P (a lot an hour): A on G1 (10 min), then B on G2 (20 min) within
/// `max_min` of A; Q (a lot every 32 min on average): only QB on G2 (20 min). G2's one
/// tool is 96 % busy, so lots queue there.
fn shared_end_step(rule: &str, max_min: Option<f64>) -> Vec<SimEvent> {
    let product = |id: &str, every: f64| -> ProductSpec {
        from_value(json!({"id": id, "name": id, "route_id": id, "wafer_starts_per_month": 25.0 * MONTH_MIN / every}))
            .unwrap()
    };
    let mut q = product("Q", 32.0);
    q.release_dist = ReleaseDist::Exponential; // random arrivals build queues
    let products = vec![product("P", 60.0), q];
    let routes: BTreeMap<String, Route> = [
        ("P".to_string(), {
            let mut a = json!({"id": "A", "name": "A", "tool_group": "G1", "process_time_min": 10.0});
            if let Some(m) = max_min {
                a["queue_time_limit"] = json!({"to_step": "B", "max_min": m});
            }
            let b = json!({"id": "B", "name": "B", "tool_group": "G2", "process_time_min": 20.0});
            from_value(json!({"id": "P", "steps": [a, b]})).unwrap()
        }),
        (
            "Q".to_string(),
            from_value(json!({"id": "Q", "steps": [
            {"id": "QB", "name": "QB", "tool_group": "G2", "process_time_min": 20.0}]}))
            .unwrap(),
        ),
    ]
    .into();
    let groups = ["G1", "G2"]
        .iter()
        .map(|g| from_value(json!({"id": g, "equipment_type": g, "count": 1, "dispatch_rule": rule})).unwrap())
        .collect::<Vec<_>>();
    let layout = Layout { id: "l".into(), site_id: "s".into(), bays: vec![], placements: vec![], issues: vec![] };
    let scenario =
        Scenario { horizon_h: 24.0 * 20.0, failures: false, transport_min: Some(1.0), ..Scenario::new("cqt") };
    let mut registry = Registry::new();
    wafertwin_sim::dispatch::register(&mut registry);
    let equipment = BTreeMap::new();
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

#[test]
fn the_cqt_rule_runs_lots_with_a_running_window_first() {
    let fifo = of(&shared_end_step("fifo", Some(30.0)), EventKind::QueueTimeViolation).len();
    let events = shared_end_step("cqt", Some(30.0));
    let cqt = of(&events, EventKind::QueueTimeViolation).len();
    // FIFO lets P lots wait behind Q lots; cqt loads them at the next free
    // tool, so a P lot waits at most one Q job (20 min) after its 1 min move
    assert!(fifo > 50, "{fifo} violations under fifo");
    assert_eq!(cqt, 0);
    // without windows cqt is FIFO
    assert_eq!(shared_end_step("cqt", None), shared_end_step("fifo", None));
    let shipped = |e: &[SimEvent]| of(e, EventKind::LotShip).len();
    assert!(shipped(&events) * 10 >= shipped(&shared_end_step("fifo", Some(30.0))) * 9);
}

/// P (a lot every 22 min on average, exponential): A on G1 (10 min), then B on
/// G2 (20 min) within 25 min of A, one tool each; G2 is ~90 % busy, so P lots
/// queue there. `max_lots` is A's start control.
fn own_end_step(max_lots: Option<u32>, seed: u64) -> Vec<SimEvent> {
    let mut p: ProductSpec =
        from_value(json!({"id": "P", "name": "P", "route_id": "P", "wafer_starts_per_month": 25.0 * MONTH_MIN / 22.0}))
            .unwrap();
    p.release_dist = ReleaseDist::Exponential;
    let products = vec![p];
    let mut limit = json!({"to_step": "B", "max_min": 25.0});
    if let Some(n) = max_lots {
        limit["max_lots"] = json!(n);
    }
    let route: Route = from_value(json!({"id": "P", "steps": [
        {"id": "A", "name": "A", "tool_group": "G1", "process_time_min": 10.0, "queue_time_limit": limit},
        {"id": "B", "name": "B", "tool_group": "G2", "process_time_min": 20.0}
    ]}))
    .unwrap();
    let routes: BTreeMap<String, Route> = [("P".to_string(), route)].into();
    let groups = ["G1", "G2"]
        .iter()
        .map(|g| from_value(json!({"id": g, "equipment_type": g, "count": 1})).unwrap())
        .collect::<Vec<_>>();
    let layout = Layout { id: "l".into(), site_id: "s".into(), bays: vec![], placements: vec![], issues: vec![] };
    let scenario =
        Scenario { horizon_h: 24.0 * 20.0, seed, failures: false, transport_min: Some(1.0), ..Scenario::new("gate") };
    let mut registry = Registry::new();
    wafertwin_sim::dispatch::register(&mut registry);
    let equipment = BTreeMap::new();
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

#[test]
fn start_control_holds_lots_before_the_window() {
    let open = own_end_step(None, 0);
    let held = own_end_step(Some(1), 0);
    let violations = |e: &[SimEvent]| of(e, EventKind::QueueTimeViolation).len();
    let shipped = |e: &[SimEvent]| of(e, EventKind::LotShip).len();
    assert!(violations(&open) > 100, "{} violations without start control", violations(&open));
    // one lot at a time between A's queue and B's track-in: A and the move
    // take 11 min, then the lot waits at most for B's current job (20 min)
    assert_eq!(violations(&held), 0);
    // G2 stays the bottleneck, so throughput hardly changes
    assert!(shipped(&held) * 100 >= shipped(&open) * 97, "{} vs {}", shipped(&held), shipped(&open));
    // never more than one lot between A's track-in and B's track-in
    let mut inside = 0i32;
    for e in &held {
        match (e.kind, e.step_id.as_deref()) {
            (EventKind::TrackIn, Some("A")) => inside += 1,
            (EventKind::TrackIn, Some("B")) => inside -= 1,
            _ => {}
        }
        assert!((0..=1).contains(&inside), "{e:?}");
    }
    // a held lot keeps its arrival: every lot still runs A in arrival order
    let order = |kind: EventKind| -> Vec<&str> {
        held.iter()
            .filter(|e| e.kind == kind && e.step_id.as_deref() == Some("A"))
            .map(|e| e.lot_id.as_deref().unwrap())
            .collect()
    };
    let queued = order(EventKind::Queue);
    let started = order(EventKind::TrackIn);
    assert_eq!(queued[..started.len()], started[..]);
    // a cap the window never reaches changes nothing
    assert_eq!(own_end_step(Some(1000), 0), open);
}
