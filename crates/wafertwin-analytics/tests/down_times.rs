//! `down_times`: mean repair and PM hours per key from an event stream.

use std::collections::BTreeMap;

use serde_json::json;
use wafertwin_analytics::{FailureLog, down_times, down_times_in};
use wafertwin_core::{EquipmentType, EventKind, Layout, ProductSpec, Registry, Route, Scenario, SimEvent, from_value};
use wafertwin_sim::{SimInput, run};

fn ev(t_h: f64, tool: &str, kind: EventKind, state: Option<&str>) -> SimEvent {
    SimEvent::new(t_h * 60.0, kind).with(|e| {
        e.tool_id = Some(tool.into());
        e.state = state.map(Into::into);
    })
}

#[test]
fn repairs_and_pms_are_timed_and_predictive_ones_left_out() {
    use EventKind::{Failure, PredictiveMaintenance, Repair, ToolState};
    let events = [
        ev(0.0, "T-1", ToolState, Some("IDLE")),
        ev(10.0, "T-1", Failure, None),
        ev(10.0, "T-1", ToolState, Some("DOWN")),
        ev(13.0, "T-1", Repair, None),
        ev(13.0, "T-1", ToolState, Some("IDLE")),
        // two PMs back to back: 2 h and 1 h
        ev(20.0, "T-1", ToolState, Some("PM")),
        ev(22.0, "T-1", ToolState, Some("PM")),
        ev(23.0, "T-1", ToolState, Some("IDLE")),
        // a maintenance after a condition alarm: not a PM
        ev(30.0, "T-1", PredictiveMaintenance, None),
        ev(30.0, "T-1", ToolState, Some("PM")),
        ev(35.0, "T-1", ToolState, Some("IDLE")),
        ev(0.0, "T-2", ToolState, Some("IDLE")),
        ev(5.0, "T-2", Failure, None),
        ev(6.0, "T-2", Repair, None),
        // a PM running at the end is not counted
        ev(40.0, "T-2", ToolState, Some("PM")),
        ev(0.0, "U-1", ToolState, Some("IDLE")),
    ];
    let d = down_times(&events, None).unwrap();
    assert_eq!(d.len(), 2);
    let t = &d[0];
    assert_eq!((t.key.as_str(), t.tools, t.repairs, t.mttr_h, t.pms, t.pm_h), ("T", 2, 2, Some(2.0), 2, Some(1.5)));
    let u = &d[1];
    assert_eq!((u.key.as_str(), u.tools, u.repairs, u.mttr_h, u.pms, u.pm_h), ("U", 1, 0, None, 0, None));
    let map = BTreeMap::from([("T-1".to_string(), "X".to_string())]);
    assert!(down_times(&events, Some(&map)).is_err(), "T-2 is not mapped");
}

#[test]
fn the_simulators_repair_and_pm_times_come_back() {
    let products: Vec<ProductSpec> =
        vec![from_value(json!({"id": "P", "name": "P", "route_id": "A", "wafer_starts_per_month": 40000.0})).unwrap()];
    let route: Route = from_value(json!({"id": "A", "steps": [
        {"id": "A-1", "name": "process", "tool_group": "T", "process_time_min": 30.0}
    ]}))
    .unwrap();
    let routes = BTreeMap::from([("A".to_string(), route)]);
    let eq: EquipmentType = from_value(json!({"id": "T", "name": "T", "footprint_m": [2.0, 3.0],
        "mtbf_h": 50.0, "mttr_h": 4.0, "pm": [{"name": "pm", "every_h": 24.0, "duration_h": 1.5}]}))
    .unwrap();
    let equipment = BTreeMap::from([("T".to_string(), eq)]);
    let groups = vec![from_value(json!({"id": "T", "equipment_type": "T", "count": 4})).unwrap()];
    let layout = {
        let mut v = Layout::default();
        v.id = "l".into();
        v.site_id = "s".into();
        v
    };
    let scenario = {
        let mut v = Scenario::new("down");
        v.horizon_h = 24.0 * 120.0;
        v.transport_min = Some(1.0);
        v
    };
    let mut registry = Registry::new();
    wafertwin_sim::dispatch::register(&mut registry);
    let events = run(SimInput::new(&products, &routes, &groups, &layout, &scenario, &equipment), &registry).unwrap();
    let d = &down_times(&events, None).unwrap()[0];
    // repairs: lognormal with mean 4 h; PMs: 1.5 h each (a failure during a PM waits for its end)
    assert!(d.repairs > 150, "{d:?}");
    assert!((d.mttr_h.unwrap() - 4.0).abs() < 0.6, "{d:?}");
    assert!(d.pms > 400 && (d.pm_h.unwrap() - 1.5).abs() < 1e-9, "{d:?}");
}

/// An event of lot `lot` on tool `tool` (if any).
fn lot_ev(t_h: f64, lot: usize, kind: EventKind, tool: Option<&str>) -> SimEvent {
    SimEvent::new(t_h * 60.0, kind).with(|e| {
        e.lot_id = Some(format!("P-L{lot:05}").into());
        e.tool_id = tool.map(Into::into);
    })
}

#[test]
fn the_work_of_the_tools_is_read_from_states_and_track_ins() {
    use EventKind::{Queue, ToolState, TrackIn};
    // batches of two every 4 h: set up for 0.5 h, run for 1.5 h; `lots_at` when they come
    let log = |lots_at: &dyn Fn(usize) -> f64, hours: usize| {
        let mut events = vec![ev(0.0, "T-1", ToolState, Some("IDLE"))];
        for i in 0..hours / 4 {
            let t = 4.0 * i as f64;
            for k in [2 * i, 2 * i + 1] {
                events.push(lot_ev(lots_at(k), k, Queue, None));
                events.push(lot_ev(t, k, TrackIn, Some("T-1")));
            }
            events.push(ev(t, "T-1", ToolState, Some("SETUP")));
            events.push(ev(t + 0.5, "T-1", ToolState, Some("PROD")));
            events.push(ev(t + 2.0, "T-1", ToolState, Some("IDLE")));
        }
        events.push(ev(hours as f64, "T-1", ToolState, Some("IDLE")));
        events
    };
    let even = |k: usize| 2.0 * k as f64;
    let d = &down_times(&log(&even, 400), None).unwrap()[0];
    assert_eq!((d.logs, d.load, d.job_h, d.variation), (1, Some(0.5), Some(2.0), Some(0.0)));
    // eight lots every 16 h: 8 and 0 by turns, 4 on average, two lots a job
    let d = &down_times(&log(&|k| 16.0 * (k / 8) as f64, 400), None).unwrap()[0];
    assert!((d.variation.unwrap() - 0.5 * 64.0 / 4.0 / 2.0).abs() < 0.2, "{d:?}");
    // too short to say, and a log without lots
    assert_eq!(down_times(&log(&even, 40), None).unwrap()[0].variation, None);
    let d = &down_times(&[ev(0.0, "T-1", ToolState, Some("IDLE"))], None).unwrap()[0];
    assert_eq!((d.load, d.job_h, d.variation), (None, None, None));

    // cut in two and joined: as one
    let all = log(&even, 800);
    let (a, b): (Vec<_>, Vec<_>) = all.iter().cloned().partition(|e| e.t < 400.0 * 60.0);
    let joined = FailureLog::of(&a).then(FailureLog::of(&b)).unwrap();
    let one = down_times(&all, None).unwrap();
    assert_eq!(down_times_in(&[joined], None).unwrap(), one);
    // apart, two logs of one tool each
    let two = down_times_in(&[FailureLog::of(&a), FailureLog::of(&all)], None).unwrap();
    assert_eq!((two[0].tools, two[0].logs), (2, 2));
}
