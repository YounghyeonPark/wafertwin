//! Stops of the whole line for PMs (`Scenario::pm_window_h`).

use std::collections::BTreeMap;

use serde_json::{Value, json};
use wafertwin_core::{
    EquipmentType, EventKind, Layout, ProductSpec, Registry, Route, Scenario, SimEvent, ToolGroup, Validate, from_value,
};
use wafertwin_sim::{SimInput, run};

/// Lots of 25 wafers every 30 min through groups A and B (2 tools each, 48 min
/// a lot: 80 % busy), without failures, for 50 days.
fn simulate(pm_a: Value, pm_b: Value, set: impl FnOnce(&mut Scenario)) -> Vec<SimEvent> {
    let products: Vec<ProductSpec> = vec![
        from_value(json!({"id": "P", "name": "P", "route_id": "R", "wafer_starts_per_month": 25.0 * 2.0 * 720.0}))
            .unwrap(),
    ];
    let step = |g: &str| json!({"id": format!("R-{g}"), "name": g, "tool_group": g, "process_time_min": 48.0});
    let route: Route = from_value(json!({"id": "R", "steps": [step("A"), step("B")]})).unwrap();
    let routes = BTreeMap::from([("R".to_string(), route)]);
    let eq = |id: &str, pm: Value| {
        let e: EquipmentType = from_value(json!({"id": id, "name": id, "footprint_m": [2.0, 3.0], "pm": pm})).unwrap();
        (id.to_string(), e)
    };
    let equipment = BTreeMap::from([eq("A", pm_a), eq("B", pm_b)]);
    let groups: Vec<ToolGroup> =
        ["A", "B"].map(|g| from_value(json!({"id": g, "equipment_type": g, "count": 2})).unwrap()).to_vec();
    let mut layout = Layout::default();
    layout.id = "l".into();
    layout.site_id = "s".into();
    let mut scenario = Scenario::new("window");
    scenario.horizon_h = 24.0 * 50.0;
    scenario.failures = false;
    scenario.transport_min = Some(1.0);
    set(&mut scenario);
    let mut registry = Registry::new();
    wafertwin_sim::dispatch::register(&mut registry);
    run(SimInput::new(&products, &routes, &groups, &layout, &scenario, &equipment), &registry).unwrap()
}

/// Start hours of the PMs of `tool`.
fn pm_starts(events: &[SimEvent], tool: &str) -> Vec<f64> {
    (events.iter())
        .filter(|e| e.kind == EventKind::ToolState && e.tool_id.as_deref() == Some(tool))
        .filter(|e| e.state.as_deref() == Some("PM"))
        .map(|e| e.t / 60.0)
        .collect()
}

/// The stops (multiples of `window`) the PMs began at: at most a job late.
fn stops(starts: &[f64], window: f64) -> Vec<u32> {
    let stop = |h: &f64| {
        let k = (h / window).floor();
        assert!(h - k * window <= 0.8 + 1e-9, "{h} is not at a stop");
        k as u32
    };
    starts.iter().map(stop).collect()
}

fn mean_cycle_time(events: &[SimEvent]) -> f64 {
    let at = |kind: EventKind| -> BTreeMap<&str, f64> {
        events.iter().filter(|e| e.kind == kind).map(|e| (e.lot_id.as_deref().unwrap(), e.t)).collect()
    };
    let (from, to) = (at(EventKind::LotRelease), at(EventKind::LotShip));
    to.iter().map(|(lot, t)| t - from[lot]).sum::<f64>() / to.len() as f64
}

#[test]
fn pms_start_at_the_stop_nearest_to_when_they_are_due() {
    let a = json!([{"name": "a", "every_h": 60.0, "duration_h": 1.0}]);
    // 25 wafers a job, 25 an hour on each tool: 1,500 wafers in 60 h, too
    let b = json!([{"name": "b", "every_wafers": 1500, "duration_h": 1.0}]);
    let events = simulate(a, b, |s| s.pm_window_h = Some(24.0));
    // due at 60, 120, 180, .. h: the mean interval stays 60 h
    let k = stops(&pm_starts(&events, "A-01"), 24.0);
    assert_eq!(k[..6], [3, 5, 8, 10, 13, 15], "{k:?}");
    for tool in ["B-01", "B-02"] {
        let k = stops(&pm_starts(&events, tool), 24.0);
        // counted from the last PM: every second or third stop
        assert!(k.windows(2).all(|w| (2..=3).contains(&(w[1] - w[0]))) && k.len() > 15, "{tool} {k:?}");
    }
    // more often than the stops: at each, once
    let often = json!([{"name": "a", "every_h": 5.0, "duration_h": 1.0}]);
    let events = simulate(often, json!([]), |s| s.pm_window_h = Some(24.0));
    let k = stops(&pm_starts(&events, "A-02"), 24.0);
    assert!(k.iter().copied().eq(1..50), "{k:?}");
}

#[test]
fn a_stop_of_the_whole_line_costs_less_than_one_group_after_the_other() {
    let pm = |first: f64| json!([{"name": "m", "every_h": 48.0, "duration_h": 4.0, "first_h": first}]);
    let ct = |window: Option<f64>| {
        let events = simulate(pm(48.0), pm(36.0), |s| s.pm_window_h = window);
        let n = pm_starts(&events, "A-01").len() + pm_starts(&events, "B-01").len();
        (mean_cycle_time(&events), n)
    };
    let ((apart, n), (stopped, m)) = (ct(None), ct(Some(48.0)));
    eprintln!("apart {apart} min, {n} PMs; the line at once {stopped} min, {m}");
    assert!(stopped < 0.85 * apart && m.abs_diff(n) <= 1);
}

#[test]
fn stops_work_with_staggered_phases_and_covering_plans() {
    let pm = json!([{"name": "week", "every_h": 48.0, "duration_h": 1.0},
        {"name": "month", "every_h": 192.0, "duration_h": 3.0, "covers": ["week"]}]);
    let events = simulate(pm, json!([]), |s| s.pm_window_h = Some(24.0));
    // the long PM's stops have no short one after it
    let (starts, k) = (pm_starts(&events, "A-01"), stops(&pm_starts(&events, "A-01"), 24.0));
    assert!(starts.len() == k.len() && k.windows(2).all(|w| w[0] < w[1]), "{k:?}");
    assert_eq!(k[..5], [2, 4, 6, 8, 10]);
    // half the tools of a group at each stop
    let week = json!([{"name": "week", "every_h": 48.0, "duration_h": 1.0}]);
    let events = simulate(week, json!([]), |s| {
        s.pm_window_h = Some(24.0);
        s.pm_stagger = true;
    });
    let (a, b) = (stops(&pm_starts(&events, "A-01"), 24.0), stops(&pm_starts(&events, "A-02"), 24.0));
    assert!(a.iter().all(|k| !b.contains(k)), "{a:?} {b:?}");
}

#[test]
fn a_window_must_be_longer_than_nothing() {
    for h in [0.0, -1.0] {
        let mut s = Scenario::new("x");
        s.pm_window_h = Some(h);
        let mut issues = Vec::new();
        s.check("scenario", &mut issues);
        assert_eq!(issues.len(), 1, "{h}");
    }
}
