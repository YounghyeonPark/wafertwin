//! Preventive maintenance and per-lot sampling on a one-tool fab.

use std::collections::BTreeMap;

use serde_json::json;
use wafertwin_core::{
    EquipmentType, EventKind, Layout, ProductSpec, Registry, Route, Scenario, SimEvent, ToolGroup, from_value,
};
use wafertwin_sim::{SimInput, run};

/// One product (lots of 25 wafers every 60 min) on route A: step 1 on tool
/// group T (30 min), then step 2 on M with `sampling` probability.
fn simulate(pm: serde_json::Value, sampling: f64, failures: bool) -> Vec<SimEvent> {
    let products: Vec<ProductSpec> = vec![
        from_value(json!({"id": "P", "name": "P", "route_id": "A", "wafer_starts_per_month": 25.0 * 720.0})).unwrap(),
    ];
    let route: Route = from_value(json!({"id": "A", "steps": [
        {"id": "A-1", "name": "process", "tool_group": "T", "process_time_min": 30.0},
        {"id": "A-2", "name": "measure", "tool_group": "M", "process_time_min": 10.0,
         "sampling_probability": sampling},
    ]}))
    .unwrap();
    let routes = BTreeMap::from([("A".to_string(), route)]);
    let equipment: BTreeMap<String, EquipmentType> = [
        from_value::<EquipmentType>(json!({"id": "T", "name": "T", "footprint_m": [2.0, 3.0],
            "mtbf_h": 50.0, "mttr_h": 3.0, "pm": pm}))
        .unwrap(),
        from_value::<EquipmentType>(json!({"id": "M", "name": "M", "footprint_m": [2.0, 3.0]})).unwrap(),
    ]
    .into_iter()
    .map(|e| (e.id.clone(), e))
    .collect();
    let groups: Vec<ToolGroup> = ["T", "M"]
        .into_iter()
        .map(|g| from_value(json!({"id": g, "equipment_type": g, "count": 1})).unwrap())
        .collect();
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
        let mut v = Scenario::new("pm");
        v.horizon_h = 24.0 * 10.0;
        v.failures = failures;
        v.transport_min = Some(1.0);
        v
    };
    let mut registry = Registry::new();
    wafertwin_sim::dispatch::register(&mut registry);
    let input = SimInput::new(&products, &routes, &groups, &layout, &scenario, &equipment);
    run(input, &registry).unwrap()
}

/// (start, end) of each state interval of `tool`, up to the last event.
fn intervals(events: &[SimEvent], tool: &str, state: &str) -> Vec<(f64, f64)> {
    let mut out = Vec::new();
    let mut open: Option<f64> = None;
    for e in events.iter().filter(|e| e.kind == EventKind::ToolState && e.tool_id.as_deref() == Some(tool)) {
        if let Some(t0) = open.take() {
            out.push((t0, e.t));
        }
        if e.state.as_deref() == Some(state) {
            open = Some(e.t);
        }
    }
    out
}

fn track_ins(events: &[SimEvent], step: &str) -> Vec<f64> {
    events.iter().filter(|e| e.kind == EventKind::TrackIn && e.step_id.as_deref() == Some(step)).map(|e| e.t).collect()
}

#[test]
fn time_based_pm_runs_every_interval_and_no_lot_starts_during_it() {
    let events = simulate(json!([{"name": "weekly", "every_h": 24.0, "duration_h": 4.0, "first_h": 12.0}]), 1.0, false);
    let pm = intervals(&events, "T-01", "PM");
    // due at 12 h, 36 h, ..., 228 h; each starts when the running job ends (<= 30 min late)
    assert_eq!(pm.len(), 10, "{pm:?}");
    for (k, &(t0, t1)) in pm.iter().enumerate() {
        let due = (12.0 + 24.0 * k as f64) * 60.0;
        assert!(due <= t0 && t0 <= due + 30.0, "PM {k} at {t0}, due {due}");
        assert_eq!(t1 - t0, 240.0);
    }
    for t in track_ins(&events, "A-1") {
        assert!(!pm.iter().any(|&(a, b)| a <= t && t < b), "track-in at {t} during a PM");
    }
}

#[test]
fn counter_based_pm_follows_the_wafers_processed() {
    // 25 wafers per lot, a PM after every 100 wafers = 4 lots
    let events = simulate(json!([{"name": "clean", "every_wafers": 100, "duration_h": 0.5}]), 1.0, false);
    let pm = intervals(&events, "T-01", "PM");
    let outs: Vec<f64> = events
        .iter()
        .filter(|e| e.kind == EventKind::TrackOut && e.step_id.as_deref() == Some("A-1"))
        .map(|e| e.t)
        .collect();
    assert!(pm.len() >= outs.len() / 4 - 1 && pm.len() <= outs.len() / 4, "{} PMs, {} lots", pm.len(), outs.len());
    // every 4th track-out starts a PM at once
    for (k, &(t0, _)) in pm.iter().enumerate() {
        assert_eq!(t0, outs[4 * k + 3]);
    }
}

#[test]
fn failures_during_a_pm_wait_for_its_end() {
    let pm = json!([{"name": "long", "every_h": 10.0, "duration_h": 5.0}]);
    let events = simulate(pm, 1.0, true);
    let pms = intervals(&events, "T-01", "PM");
    let downs = intervals(&events, "T-01", "DOWN");
    assert!(!downs.is_empty() && !pms.is_empty());
    for &(d0, _) in &downs {
        assert!(!pms.iter().any(|&(a, b)| a < d0 && d0 < b), "failure at {d0} inside a PM");
    }
    let failures = events.iter().filter(|e| e.kind == EventKind::Failure).count();
    let repairs = events.iter().filter(|e| e.kind == EventKind::Repair).count();
    assert!(failures - repairs <= 1);
}

#[test]
fn sampled_steps_run_for_about_their_share_of_lots() {
    let all = simulate(json!([]), 1.0, false);
    let some = simulate(json!([]), 0.25, false);
    let (n, k) = (track_ins(&all, "A-2").len(), track_ins(&some, "A-2").len());
    let share = k as f64 / track_ins(&some, "A-1").len() as f64;
    assert!(n > 200 && (0.18..0.32).contains(&share), "{k} of {n}: {share}");
    // every lot still ships
    let shipped = |ev: &[SimEvent]| ev.iter().filter(|e| e.kind == EventKind::LotShip).count();
    assert!(shipped(&some) >= shipped(&all));
}
