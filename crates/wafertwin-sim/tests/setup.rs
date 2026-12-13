//! Setups: setup states, setup times, setup avoidance (`ls`).

use std::collections::BTreeMap;

use serde_json::{Value, json};
use wafertwin_core::{EquipmentType, EventKind, Layout, ProductSpec, Registry, Route, Scenario, SimEvent, from_value};
use wafertwin_sim::{SimInput, run};

const MONTH_MIN: f64 = 30.0 * 24.0 * 60.0;

/// Products X and Y (a lot each every 40 min) on one step each on group L
/// (`tools` tools, 10 min per lot), needing setup state X or Y (20 min).
/// `extra` goes into both steps.
fn simulate(tools: u32, rule: &str, extra: Value, failures: bool) -> Vec<SimEvent> {
    simulate_on(tools, rule, extra, failures, json!({}))
}

/// [`simulate`] with extra fields of equipment type L.
fn simulate_on(tools: u32, rule: &str, extra: Value, failures: bool, eq: Value) -> Vec<SimEvent> {
    let products: Vec<ProductSpec> = ["X", "Y"]
        .into_iter()
        .map(|p| {
            from_value(json!({"id": p, "name": p, "route_id": p, "wafer_starts_per_month": 25.0 * MONTH_MIN / 40.0}))
                .unwrap()
        })
        .collect();
    let routes: BTreeMap<String, Route> = ["X", "Y"]
        .into_iter()
        .map(|p| {
            let mut step = json!({"id": format!("{p}-1"), "name": "litho", "tool_group": "L",
                "process_time_min": 10.0, "setup": p, "setup_min": 20.0});
            step.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
            (p.to_string(), from_value(json!({"id": p, "steps": [step]})).unwrap())
        })
        .collect();
    let mut l = json!({"id": "L", "name": "L", "footprint_m": [2.0, 3.0], "mtbf_h": 10.0, "mttr_h": 1.0});
    l.as_object_mut().unwrap().extend(eq.as_object().unwrap().clone());
    let equipment: BTreeMap<String, EquipmentType> = [("L".to_string(), from_value(l).unwrap())].into();
    let groups =
        vec![from_value(json!({"id": "L", "equipment_type": "L", "count": tools, "dispatch_rule": rule})).unwrap()];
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
        let mut v = Scenario::new("setup");
        v.horizon_h = 24.0 * 5.0;
        v.failures = failures;
        v.transport_min = Some(1.0);
        v
    };
    let mut registry = Registry::new();
    wafertwin_sim::dispatch::register(&mut registry);
    let input = SimInput::new(&products, &routes, &groups, &layout, &scenario, &equipment);
    run(input, &registry).unwrap()
}

/// (tool, state, start, end) of every tool state interval.
fn intervals(events: &[SimEvent]) -> Vec<(String, String, f64, f64)> {
    let mut open: BTreeMap<String, (String, f64)> = BTreeMap::new();
    let mut out = Vec::new();
    for e in events.iter().filter(|e| e.kind == EventKind::ToolState) {
        let tool = e.tool_id.as_deref().unwrap().to_string();
        if let Some((state, t0)) = open.insert(tool.clone(), (e.state.as_deref().unwrap().to_string(), e.t)) {
            out.push((tool, state, t0, e.t));
        }
    }
    out
}

fn count(events: &[SimEvent], state: &str) -> usize {
    events.iter().filter(|e| e.kind == EventKind::ToolState && e.state.as_deref() == Some(state)).count()
}

fn shipped(events: &[SimEvent]) -> usize {
    events.iter().filter(|e| e.kind == EventKind::LotShip).count()
}

#[test]
fn a_tool_is_set_up_when_the_setup_state_changes() {
    let events = simulate(1, "fifo", json!({}), false);
    let setups: Vec<_> = intervals(&events).into_iter().filter(|i| i.1 == "SETUP").collect();
    // FIFO alternates X and Y lots, so nearly every job needs a setup
    let jobs = events.iter().filter(|e| e.kind == EventKind::TrackIn).count();
    assert!(setups.len() * 10 > jobs * 9, "{} setups for {jobs} jobs", setups.len());
    assert!(setups.iter().all(|i| i.3 - i.2 == 20.0), "{setups:?}");
    // a track-out comes 30 min after its track-in: 20 min setup + 10 min process
    let mut ins = BTreeMap::new();
    for e in &events {
        let lot = e.lot_id.clone();
        match e.kind {
            EventKind::TrackIn => {
                ins.insert(lot, e.t);
            }
            EventKind::TrackOut => assert!(e.t - ins[&lot] == 30.0 || e.t - ins[&lot] == 10.0),
            _ => {}
        }
    }
}

#[test]
fn setup_avoidance_runs_lots_of_the_current_setup_first() {
    let fifo = simulate(1, "fifo", json!({}), false);
    let ls = simulate(1, "ls", json!({}), false);
    // FIFO sets up for nearly every lot and falls behind; ls runs a setup's queue out first
    // (a switch still follows whenever that queue runs dry)
    assert!(count(&ls, "SETUP") < count(&fifo, "SETUP"), "{} vs {}", count(&ls, "SETUP"), count(&fifo, "SETUP"));
    assert!(shipped(&ls) * 5 > shipped(&fifo) * 6, "{} vs {}", shipped(&ls), shipped(&fifo));
}

#[test]
fn lots_go_to_a_free_tool_already_set_up_for_them() {
    // two tools, at most one lot of each product at a time: each tool keeps its state
    let events = simulate(2, "fifo", json!({}), false);
    assert_eq!(count(&events, "SETUP"), 2, "only the first setup of each tool");
}

#[test]
fn setup_always_sets_up_before_every_job() {
    let events = simulate(2, "fifo", json!({"setup_always": true}), false);
    let jobs = events.iter().filter(|e| e.kind == EventKind::TrackIn).count();
    assert_eq!(count(&events, "SETUP"), jobs);
}

#[test]
fn a_failure_during_a_setup_delays_it_by_the_repair() {
    let events = simulate(1, "ls", json!({}), true);
    let iv = intervals(&events);
    assert!(events.iter().any(|e| e.kind == EventKind::Failure));
    // every track-in to track-out span is setup (if any) + process + the down time within it
    let mut ins = BTreeMap::new();
    let mut checked_setup_failure = false;
    for e in &events {
        match e.kind {
            EventKind::TrackIn => {
                ins.insert(e.lot_id.clone(), e.t);
            }
            EventKind::TrackOut => {
                let t0 = ins[&e.lot_id];
                let overlap = |state: &str| -> f64 {
                    iv.iter().filter(|i| i.1 == state).map(|i| (i.3.min(e.t) - i.2.max(t0)).max(0.0)).sum()
                };
                let (down, setup, prod) = (overlap("DOWN"), overlap("SETUP"), overlap("PROD"));
                assert!((e.t - t0 - down - setup - prod).abs() < 1e-6, "{e:?}");
                assert!((prod - 10.0).abs() < 1e-6 && (setup == 0.0 || (setup - 20.0).abs() < 1e-6), "{e:?}");
                checked_setup_failure |= down > 0.0 && setup > 0.0;
            }
            _ => {}
        }
    }
    // the state after a repair is the one before the failure
    for w in iv.windows(2) {
        if w[0].1 == "DOWN" && w[1].1 == "SETUP" {
            checked_setup_failure = true;
        }
    }
    assert!(checked_setup_failure, "no failure fell into a setup; pick another MTBF");
}

#[test]
fn steps_without_setups_and_spec_checks() {
    let bad: Result<Route, _> = from_value(json!({"id": "R", "steps": [
        {"id": "s", "name": "s", "tool_group": "L", "process_time_min": 1.0, "setup_min": 5.0}]}));
    assert!(bad.unwrap_err().to_string().contains("setup"));
    let bad: Result<Route, _> = from_value(json!({"id": "R", "steps": [
        {"id": "s", "name": "s", "tool_group": "L", "process_time_min": 1.0, "setup": "a", "setup_min": -1.0}]}));
    assert!(bad.is_err());
    // a zero setup time changes the state without a SETUP interval
    let events = simulate(1, "fifo", json!({"setup_min": 0.0}), false);
    assert_eq!(count(&events, "SETUP"), 0);
}

#[test]
fn the_setup_matrix_sets_the_time_of_each_change() {
    let matrix = json!({"setup_changes": [
        {"from": "X", "to": "Y", "setup_min": 5.0},
        {"from": "Y", "to": "X", "setup_min": 15.0},
        {"to": "X", "setup_min": 30.0},
    ]});
    let events = simulate_on(1, "fifo", json!({}), false, matrix);
    let mut changes: Vec<(Option<String>, String, f64)> = Vec::new();
    let mut state: Option<String> = None;
    let iv = intervals(&events);
    for e in events.iter().filter(|e| e.kind == EventKind::TrackIn) {
        let want = e.lot_id.as_deref().unwrap()[..1].to_string();
        if state.as_deref() != Some(want.as_str()) {
            let setup = iv.iter().find(|i| i.1 == "SETUP" && i.2 == e.t).map_or(0.0, |i| i.3 - i.2);
            changes.push((state.replace(want.clone()), want, setup));
        }
    }
    for (from, to, min) in &changes {
        let want = match (from.as_deref(), to.as_str()) {
            (Some("X"), "Y") => 5.0,
            (Some("Y"), "X") => 15.0,
            (None, "X") => 30.0,
            (None, "Y") => 20.0, // not in the matrix: the step's setup_min
            other => panic!("{other:?}"),
        };
        assert_eq!(*min, want, "{from:?} -> {to}");
    }
    assert!(changes.len() > 100);
}

#[test]
fn a_setup_campaign_keeps_the_state_for_its_minimal_runs() {
    let matrix = |runs: u32| {
        json!({"setup_changes": [
            {"to": "X", "setup_min": 20.0, "min_runs": runs}, {"to": "Y", "setup_min": 20.0, "min_runs": runs}
        ]})
    };
    let single = simulate_on(1, "fifo", json!({}), false, matrix(1));
    let campaign = simulate_on(1, "fifo", json!({}), false, matrix(3));
    // FIFO alternates X and Y, a setup before nearly every job; the campaign
    // keeps the state while lots of it wait, so the tool keeps up
    assert!(count(&single, "SETUP") >= shipped(&single));
    assert!(count(&campaign, "SETUP") * 3 < shipped(&campaign) * 2);
    assert!(shipped(&campaign) > shipped(&single) * 4 / 3);
    // the state changes before its third job only when no lot of it waits
    let mut waiting: BTreeMap<String, ()> = BTreeMap::new();
    let (mut state, mut run) = (String::new(), 0);
    for e in &campaign {
        let lot = e.lot_id.as_deref().unwrap_or_default().to_string();
        match e.kind {
            EventKind::Queue => {
                waiting.insert(lot, ());
            }
            EventKind::TrackIn => {
                waiting.remove(&lot);
                let p = lot[..1].to_string();
                if p == state {
                    run += 1;
                } else {
                    let left = waiting.keys().any(|l| l.starts_with(state.as_str()) && !state.is_empty());
                    assert!(run >= 3 || !left, "{} after {run} of {state} at {}", lot, e.t);
                    (state, run) = (p, 1);
                }
            }
            _ => {}
        }
    }
    // min_runs 1 is the default
    assert_eq!(single, simulate(1, "fifo", json!({}), false));
}
