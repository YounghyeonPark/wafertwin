//! A PM that leaves the tool as good as new (`Maintenance::as_good_as_new`).

use std::collections::BTreeMap;

use serde_json::{Value, json};
use wafertwin_core::{EquipmentType, EventKind, Layout, ProductSpec, Registry, Route, Scenario, SimEvent, from_value};
use wafertwin_sim::{SimInput, run};

/// One tool of type T (`eq` merged in) running a 30 min step for lots every
/// hour, 120 days.
fn simulate(eq: Value, seed: u64) -> Vec<SimEvent> {
    let products: Vec<ProductSpec> = vec![
        from_value(json!({"id": "P", "name": "P", "route_id": "A", "wafer_starts_per_month": 25.0 * 720.0})).unwrap(),
    ];
    let route: Route = from_value(json!({"id": "A", "steps": [
        {"id": "A-1", "name": "process", "tool_group": "T", "process_time_min": 30.0}
    ]}))
    .unwrap();
    let routes = BTreeMap::from([("A".to_string(), route)]);
    let mut e = json!({"id": "T", "name": "T", "footprint_m": [2.0, 3.0], "mtbf_h": 100.0, "mttr_h": 2.0});
    e.as_object_mut().unwrap().extend(eq.as_object().unwrap().clone());
    let equipment = BTreeMap::from([("T".to_string(), from_value::<EquipmentType>(e).unwrap())]);
    let groups = vec![from_value(json!({"id": "T", "equipment_type": "T", "count": 1})).unwrap()];
    let layout = {
        let mut v = Layout::default();
        v.id = "l".into();
        v.site_id = "s".into();
        v
    };
    let scenario = {
        let mut v = Scenario::new("renewal");
        v.horizon_h = 24.0 * 120.0;
        v.seed = seed;
        v.transport_min = Some(1.0);
        v
    };
    let mut registry = Registry::new();
    wafertwin_sim::dispatch::register(&mut registry);
    let input = SimInput::new(&products, &routes, &groups, &layout, &scenario, &equipment);
    run(input, &registry).unwrap()
}

fn failures(eq: Value) -> usize {
    (0..5).map(|s| simulate(eq.clone(), s).iter().filter(|e| e.kind == EventKind::Failure).count()).sum()
}

#[test]
fn a_renewing_pm_prevents_wear_out_failures() {
    // Weibull shape 3, mean 100 h: a tool renewed every 24 h rarely reaches its wear-out
    let wear = |agn: bool| {
        json!({"failure_dist": "weibull", "weibull_shape": 3.0,
               "pm": [{"name": "pm", "every_h": 24.0, "duration_h": 1.0, "as_good_as_new": agn}]})
    };
    let (kept, renewed) = (failures(wear(false)), failures(wear(true)));
    // 5 runs of 120 days: ~140 failures with the PM not renewing, a handful with
    assert!(kept > 100, "{kept}");
    assert!(renewed * 10 < kept, "{renewed} renewed vs {kept}");
}

#[test]
fn a_renewing_pm_does_not_help_against_random_failures() {
    // exponential failures have no memory: renewing changes the draws, not the rate
    let random = |agn: bool| json!({"pm": [{"name": "pm", "every_h": 24.0, "duration_h": 1.0, "as_good_as_new": agn}]});
    let (kept, renewed) = (failures(random(false)) as f64, failures(random(true)) as f64);
    assert!((renewed / kept - 1.0).abs() < 0.2, "{renewed} renewed vs {kept}");
}

#[test]
fn without_the_flag_the_pm_leaves_failures_as_they_were() {
    let plain = json!({"pm": [{"name": "pm", "every_h": 24.0, "duration_h": 1.0}]});
    let explicit = json!({"pm": [{"name": "pm", "every_h": 24.0, "duration_h": 1.0, "as_good_as_new": false}]});
    assert_eq!(simulate(plain, 1), simulate(explicit, 1));
}

#[test]
fn restoration_one_is_as_good_as_new_and_a_half_falls_between() {
    let pm = |extra: Value| {
        let mut p = json!({"name": "pm", "every_h": 24.0, "duration_h": 1.0});
        p.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        json!({"failure_dist": "weibull", "weibull_shape": 3.0, "pm": [p]})
    };
    let new = pm(json!({"as_good_as_new": true}));
    assert_eq!(simulate(pm(json!({"restoration": 1.0})), 2), simulate(new.clone(), 2));
    let (full, half, none) = (failures(new), failures(pm(json!({"restoration": 0.5}))), failures(pm(json!({}))));
    assert!(full < half && half < none, "{full} < {half} < {none}");
}

#[test]
fn restoration_is_a_share() {
    let pm =
        |p: Value| from_value::<EquipmentType>(json!({"id": "T", "name": "T", "footprint_m": [1.0, 1.0], "pm": [p]}));
    assert!(pm(json!({"name": "p", "every_h": 9.0, "duration_h": 1.0, "restoration": 0.3})).is_ok());
    assert!(pm(json!({"name": "p", "every_h": 9.0, "duration_h": 1.0, "restoration": 1.5})).is_err());
    assert!(pm(json!({"name": "p", "every_h": 9.0, "duration_h": 1.0, "restoration": 0.0})).is_err());
    let both = json!({"name": "p", "every_h": 9.0, "duration_h": 1.0, "restoration": 0.5, "as_good_as_new": true});
    assert!(pm(both).is_err());
}

#[test]
fn a_restoring_pm_after_a_repair_starts_from_the_repaired_tool() {
    // PMs due every 6 h, repairs of 2 h: many PMs start as a repair ends
    // (or while the tool is down); the failure clock restarts once, at the
    // PM's end, so no failure shows during a PM
    for (r, agn) in [(json!(1.0), false), (json!(0.5), false), (Value::Null, true)] {
        let mut pm = json!({"name": "pm", "every_h": 6.0, "duration_h": 1.0});
        if agn {
            pm["as_good_as_new"] = json!(true);
        } else {
            pm["restoration"] = r.clone();
        }
        let eq = json!({"failure_dist": "weibull", "weibull_shape": 2.0, "mtbf_h": 20.0, "pm": [pm]});
        let (mut failures, mut pm_after_repair) = (0, 0);
        for seed in 0..3 {
            let events = simulate(eq.clone(), seed);
            let mut in_pm = false;
            let mut last_repair = f64::NAN;
            for e in &events {
                match e.kind {
                    EventKind::ToolState => {
                        let pm = e.state.as_deref() == Some("PM");
                        pm_after_repair += usize::from(pm && !in_pm && e.t == last_repair);
                        in_pm = pm;
                    }
                    EventKind::Failure => {
                        assert!(!in_pm, "r {r} seed {seed}: failure during a PM at {}", e.t);
                        failures += 1;
                    }
                    EventKind::Repair => last_repair = e.t,
                    _ => {}
                }
            }
        }
        assert!(failures > 30 && pm_after_repair > 5, "r {r}: {failures} {pm_after_repair}");
    }
}
