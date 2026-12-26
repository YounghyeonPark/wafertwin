//! PMs done together in one stop (`EquipmentType::pm_merge`) or including
//! each other's work (`Maintenance::covers`) on one tool.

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

#[test]
fn a_covered_plan_counts_from_the_pm_that_covers_it() {
    let pm = |covers: Value| {
        json!({"pm": [{"name": "short", "every_h": 48.0, "duration_h": 4.0},
            {"name": "long", "every_h": 120.0, "duration_h": 10.0, "covers": covers}]})
    };
    let apart = stops(&simulate(pm(json!([])), false));
    near(&apart[..5], &[(48.0, 4.0), (96.0, 4.0), (120.0, 10.0), (144.0, 4.0), (192.0, 4.0)]);
    let covered = stops(&simulate(pm(json!(["short"])), false));
    near(&covered[..5], &[(48.0, 4.0), (96.0, 4.0), (120.0, 10.0), (168.0, 4.0), (216.0, 4.0)]);
}

#[test]
fn a_covered_plan_due_at_the_same_time_is_left_out() {
    // whichever plan comes first, and through one in between
    let short = json!({"name": "short", "every_h": 30.0, "duration_h": 2.0});
    let mid = json!({"name": "mid", "every_h": 60.0, "duration_h": 4.0, "covers": ["short"]});
    let long = json!({"name": "long", "every_h": 120.0, "duration_h": 9.0, "covers": ["mid"]});
    let want = [(30.0, 2.0), (60.0, 4.0), (90.0, 2.0), (120.0, 9.0), (150.0, 2.0), (180.0, 4.0), (210.0, 2.0)];
    for pm in [json!([short, mid, long]), json!([long, mid, short])] {
        near(&stops(&simulate(json!({"pm": pm}), false))[..7], &want);
    }
}

#[test]
fn covered_wafer_counters_start_again() {
    let pm = json!([{"name": "a", "every_wafers": 500, "duration_h": 5.0},
        {"name": "b", "every_wafers": 1250, "duration_h": 8.0, "covers": ["a"]}]);
    let lengths: Vec<f64> = stops(&simulate(json!({"pm": pm}), false)).iter().map(|s| s.1.round()).collect();
    assert_eq!(lengths[..5], [5.0, 5.0, 8.0, 5.0, 5.0]);
}

#[test]
fn a_covered_plan_adds_nothing_to_a_merged_stop() {
    let pm = json!([{"name": "short", "every_h": 110.0, "duration_h": 3.0},
        {"name": "long", "every_h": 100.0, "duration_h": 8.0, "covers": ["short"]}]);
    let merged = stops(&simulate(json!({"pm": pm, "pm_merge": {"window": 0.2}}), false));
    near(&merged, &[(100.0, 8.0), (200.0, 8.0)]);
}

#[test]
fn covers_are_checked() {
    let a = |covers: Value| json!({"name": "a", "every_h": 50.0, "duration_h": 3.0, "covers": covers});
    let b = json!({"name": "b", "every_h": 90.0, "duration_h": 5.0, "covers": ["a"]});
    let of =
        |pm: Value| from_value::<EquipmentType>(json!({"id": "T", "name": "T", "footprint_m": [2.0, 3.0], "pm": pm}));
    let mut t = of(json!([a(json!([])), b])).unwrap();
    for bad in [
        json!([a(json!(["a"]))]),
        json!([a(json!(["c"]))]),
        json!([a(json!(["b"])), b]),
        json!([{"name": "a", "every_h": 50.0, "duration_h": 3.0, "grace": 1.0}]),
    ] {
        assert!(of(bad.clone()).is_err(), "{bad}");
    }
    // a plan taken out hands on what it covers
    let c: EquipmentType =
        of(json!([a(json!([])), b, {"name": "c", "every_h": 200.0, "duration_h": 9.0, "covers": ["b"]}])).unwrap();
    assert_eq!(c.covered_pms(2), [0, 1]);
    let mut less = c.clone();
    less.retain_pm(|m| m.name != "b");
    assert_eq!(less.pm[1].covers, ["a"]);
    t.retain_pm(|m| m.name != "a");
    assert!(t.pm[0].covers.is_empty());
}

#[test]
fn a_plan_waits_within_its_grace_for_one_that_covers_it() {
    let pm = |grace: f64| {
        json!({"pm": [{"name": "short", "every_h": 60.0, "duration_h": 3.0, "grace": grace},
            {"name": "long", "every_h": 130.0, "duration_h": 8.0, "covers": ["short"]}]})
    };
    // due at 120 h, 10 h before the long one: 0.2 x 60 h reaches it
    near(&stops(&simulate(pm(0.2), false)), &[(60.0, 3.0), (130.0, 8.0), (190.0, 3.0)]);
    for short_of_it in [0.0, 0.1] {
        near(&stops(&simulate(pm(short_of_it), false))[..3], &[(60.0, 3.0), (120.0, 3.0), (130.0, 8.0)]);
    }
}

#[test]
fn a_grace_without_a_covering_plan_changes_nothing() {
    let pm = |grace: f64| {
        json!({"pm": [{"name": "a", "every_h": 60.0, "duration_h": 3.0, "grace": grace},
            {"name": "b", "every_h": 62.0, "duration_h": 8.0},
            {"name": "c", "every_wafers": 500, "duration_h": 2.0, "grace": grace}]})
    };
    assert_eq!(simulate(pm(0.0), false), simulate(pm(0.9), false));
}

#[test]
fn a_plan_does_not_wait_past_its_grace_when_the_covering_one_waits_too() {
    // mid falls due at 130 h and waits for long at 150 h; short, due at 120 h,
    // may wait until 132 h only: it is done when mid is put off
    let pm = json!([{"name": "short", "every_h": 60.0, "duration_h": 3.0, "grace": 0.2},
        {"name": "mid", "every_h": 130.0, "duration_h": 5.0, "covers": ["short"], "grace": 0.2},
        {"name": "long", "every_h": 150.0, "duration_h": 9.0, "covers": ["mid"]}]);
    near(&stops(&simulate(json!({"pm": pm}), false)), &[(60.0, 3.0), (130.0, 3.0), (150.0, 9.0), (210.0, 3.0)]);
}

#[test]
fn wafer_counters_wait_within_their_grace() {
    // lots of 25 wafers: a at 500 and 1,000, b at 1,150
    let lengths = |grace: f64, merge: bool| {
        let mut t = json!({"pm": [{"name": "a", "every_wafers": 500, "duration_h": 5.0, "grace": grace},
            {"name": "b", "every_wafers": 1150, "duration_h": 8.0, "covers": ["a"]},
            {"name": "other", "every_wafers": 1050, "duration_h": 6.0}]});
        if merge {
            t["pm_merge"] = json!({"window": 0.0});
        }
        let s = stops(&simulate(t, false));
        s.iter().take(4).map(|s| s.1.round()).collect::<Vec<f64>>()
    };
    assert_eq!(lengths(0.0, false), [5.0, 5.0, 6.0, 8.0]);
    assert_eq!(lengths(0.2, false), [5.0, 5.0, 6.0, 8.0]);
    assert_eq!(lengths(0.3, false)[..3], [5.0, 6.0, 8.0]);
    // while it waits it does not join another plan's stop
    assert_eq!(lengths(0.3, true)[..3], [5.0, 6.0, 8.0]);
}
