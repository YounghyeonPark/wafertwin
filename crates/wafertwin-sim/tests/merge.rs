//! PMs done together in one stop (`EquipmentType::pm_merge`) on one tool.

use std::collections::BTreeMap;

use serde_json::{Value, json};
use wafertwin_core::{
    EquipmentType, EventKind, Layout, ProductSpec, Registry, Route, Scenario, SimEvent, ToolGroup, from_value,
};
use wafertwin_sim::{SimInput, run};

/// Ten days of 25-wafer lots every 2 h, 30 min each, on one tool of a type
/// with `fields`.
fn simulate(fields: Value, failures: bool) -> Vec<SimEvent> {
    let products: Vec<ProductSpec> = vec![
        from_value(json!({"id": "P", "name": "P", "route_id": "A", "wafer_starts_per_month": 25.0 * 360.0})).unwrap(),
    ];
    let route: Route = from_value(json!({"id": "A", "steps": [
        {"id": "A-1", "name": "process", "tool_group": "T", "process_time_min": 30.0},
    ]}))
    .unwrap();
    let routes = BTreeMap::from([("A".to_string(), route)]);
    let mut t = json!({"id": "T", "name": "T", "footprint_m": [2.0, 3.0]});
    t.as_object_mut().unwrap().extend(fields.as_object().unwrap().clone());
    let t: EquipmentType = from_value(t).unwrap();
    let equipment = BTreeMap::from([("T".to_string(), t)]);
    let groups: Vec<ToolGroup> = vec![from_value(json!({"id": "T", "equipment_type": "T", "count": 1})).unwrap()];
    let layout = {
        let mut v = Layout::default();
        v.id = "l".into();
        v.site_id = "s".into();
        v
    };
    let scenario = {
        let mut v = Scenario::new("merge");
        v.horizon_h = 24.0 * 10.0;
        v.failures = failures;
        v.transport_min = Some(1.0);
        v
    };
    let mut registry = Registry::new();
    wafertwin_sim::dispatch::register(&mut registry);
    run(SimInput::new(&products, &routes, &groups, &layout, &scenario, &equipment), &registry).unwrap()
}

/// (start, length) of every PM stop that ends, in hours.
fn stops(events: &[SimEvent]) -> Vec<(f64, f64)> {
    let states: Vec<_> = events.iter().filter(|e| e.kind == EventKind::ToolState).collect();
    (states.windows(2))
        .filter(|w| w[0].state.as_deref() == Some("PM"))
        .map(|w| (w[0].t / 60.0, (w[1].t - w[0].t) / 60.0))
        .collect()
}

fn near(stops: &[(f64, f64)], want: &[(f64, f64)]) {
    // a running job (30 min) may hold a PM up
    assert_eq!(stops.len(), want.len(), "{stops:?}");
    for (s, w) in stops.iter().zip(want) {
        assert!(s.0 >= w.0 - 1e-6 && s.0 < w.0 + 1.1 && (s.1 - w.1).abs() < 1e-6, "{stops:?}");
    }
}

#[test]
fn plans_due_soon_join_and_restart_their_calendar() {
    let pm = json!([{"name": "short", "every_h": 70.0, "duration_h": 3.0},
                    {"name": "long", "every_h": 60.0, "duration_h": 8.0}]);
    // apart: each on its own calendar
    let apart = stops(&simulate(json!({"pm": pm}), false));
    near(&apart, &[(60.0, 8.0), (70.0, 3.0), (120.0, 8.0), (140.0, 3.0), (180.0, 8.0), (210.0, 3.0)]);
    // the short one, 10 of 70 h early, joins the long one: 8 + (3 - 1) h, and
    // next falls due 70 h after that stop
    let merged = stops(&simulate(json!({"pm": pm, "pm_merge": {"window": 0.2, "saved_h": 1.0}}), false));
    near(&merged, &[(60.0, 10.0), (120.0, 10.0), (180.0, 10.0)]);
    // saving more than the joining PM takes: the longer one covers it
    let covered = stops(&simulate(json!({"pm": pm, "pm_merge": {"window": 0.2, "saved_h": 5.0}}), false));
    near(&covered, &[(60.0, 8.0), (120.0, 8.0), (180.0, 8.0)]);
    // too early for a narrow window: as apart
    let narrow = simulate(json!({"pm": pm, "pm_merge": {"window": 0.1, "saved_h": 1.0}}), false);
    assert_eq!(stops(&narrow)[0], apart[0]);
}

#[test]
fn a_window_of_zero_joins_only_plans_already_due() {
    let pm =
        json!([{"name": "a", "every_h": 48.0, "duration_h": 4.0}, {"name": "b", "every_h": 96.0, "duration_h": 6.0}]);
    let apart = stops(&simulate(json!({"pm": pm}), false));
    let merged = stops(&simulate(json!({"pm": pm, "pm_merge": {"saved_h": 1.5}}), false));
    let hours = |s: &[(f64, f64)]| s.iter().map(|x| x.1).sum::<f64>();
    // both due at 96 and 192 h: one stop each time, 1.5 h shorter
    assert_eq!(merged.len(), 4);
    assert!((merged[1].1 - 8.5).abs() < 1e-9 && (merged[3].1 - 8.5).abs() < 1e-9, "{merged:?}");
    assert!((hours(&apart) - hours(&merged) - 3.0).abs() < 1e-9);
}

#[test]
fn wafer_counters_join_and_start_again() {
    let pm = json!([{"name": "a", "every_wafers": 500, "duration_h": 5.0}, {"name": "b", "every_wafers": 1150, "duration_h": 2.0}]);
    let merged = stops(&simulate(json!({"pm": pm, "pm_merge": {"window": 0.2, "saved_h": 0.5}}), false));
    // b at 1,000 of 1,150 wafers (13 % left) joins every second a
    let lengths: Vec<f64> = merged.iter().map(|s| (s.1 * 10.0).round() / 10.0).collect();
    assert_eq!(lengths[..4], [5.0, 6.5, 5.0, 6.5], "{merged:?}");
}

#[test]
fn a_longer_plan_is_not_done_early_for_a_shorter_one() {
    let pm = json!([{"name": "short", "every_h": 60.0, "duration_h": 3.0}, {"name": "long", "every_h": 70.0, "duration_h": 8.0}]);
    let merged = stops(&simulate(json!({"pm": pm, "pm_merge": {"window": 0.2, "saved_h": 1.0}}), false));
    near(&merged[..2], &[(60.0, 3.0), (70.0, 8.0)]);
}

#[test]
fn a_type_with_one_plan_runs_as_without_a_merge() {
    let fields = |merge: Option<Value>| {
        let mut v = json!({"mtbf_h": 40.0, "mttr_h": 2.0, "failure_dist": "weibull", "weibull_shape": 2.0,
            "pm": [{"name": "a", "every_h": 30.0, "duration_h": 3.0, "duration_offset_h": 1.0, "restoration": 0.3}]});
        if let Some(m) = merge {
            v["pm_merge"] = m;
        }
        v
    };
    assert_eq!(simulate(fields(None), true), simulate(fields(Some(json!({"window": 0.9, "saved_h": 2.0}))), true));
}

#[test]
fn restorations_of_merged_pms_add_up() {
    let shape = json!({"mtbf_h": 40.0, "mttr_h": 2.0, "failure_dist": "weibull", "weibull_shape": 2.0});
    let with = |more: Value| {
        let mut v = shape.clone();
        v.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        simulate(v, true)
    };
    // two halves in one stop take off three quarters
    let two = with(json!({"pm": [{"name": "a", "every_h": 48.0, "duration_h": 4.0, "restoration": 0.5},
        {"name": "b", "every_h": 48.0, "duration_h": 4.0, "restoration": 0.5}], "pm_merge": {"saved_h": 4.0}}));
    let one = with(json!({"pm": [{"name": "a", "every_h": 48.0, "duration_h": 4.0, "restoration": 0.75}]}));
    assert_eq!(two, one);
}

#[test]
fn a_merge_is_checked() {
    for bad in [json!({"window": 1.0}), json!({"window": -0.1}), json!({"saved_h": -1.0}), json!({"hours": 1.0})] {
        let t = json!({"id": "T", "name": "T", "footprint_m": [2.0, 3.0], "pm_merge": bad});
        assert!(from_value::<EquipmentType>(t).is_err(), "{bad}");
    }
}
