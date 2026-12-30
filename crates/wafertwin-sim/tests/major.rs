//! Failures that damage the tool (`EquipmentType::major_failure`).

use std::collections::BTreeMap;

use serde_json::{Value, json};
use wafertwin_core::{EquipmentType, EventKind, Layout, ProductSpec, Registry, Route, Scenario, SimEvent, from_value};
use wafertwin_sim::{SimInput, run};

/// One tool failing every 20 h (1 h to repair) for 400 days, a lot a day; `eq` goes into its type.
fn simulate(eq: Value) -> Vec<SimEvent> {
    let products: Vec<ProductSpec> =
        vec![from_value(json!({"id": "P", "name": "P", "route_id": "R", "wafer_starts_per_month": 750.0})).unwrap()];
    let route: Route = from_value(json!({"id": "R", "steps": [
        {"id": "a", "name": "a", "tool_group": "A", "process_time_min": 50.0}
    ]}))
    .unwrap();
    let mut e = json!({"id": "A", "name": "A", "footprint_m": [2.0, 3.0], "mtbf_h": 20.0, "mttr_h": 1.0});
    e.as_object_mut().unwrap().extend(eq.as_object().unwrap().clone());
    let equipment = BTreeMap::from([("A".to_string(), from_value::<EquipmentType>(e).unwrap())]);
    let groups = vec![from_value(json!({"id": "A", "equipment_type": "A", "count": 1})).unwrap()];
    let scenario = Scenario::new("major").with(|s| {
        s.horizon_h = 24.0 * 400.0;
        s.transport_min = Some(1.0);
    });
    let mut registry = Registry::new();
    wafertwin_sim::register(&mut registry);
    let routes = BTreeMap::from([("R".to_string(), route)]);
    let layout = Layout::default();
    run(SimInput::new(&products, &routes, &groups, &layout, &scenario, &equipment), &registry).unwrap()
}

/// Per failure: hours up before it, hours to its repair, and its `value`.
fn failures(events: &[SimEvent]) -> Vec<(f64, f64, Option<f64>)> {
    let (mut out, mut up, mut down) = (Vec::new(), 0.0, None);
    for e in events {
        match e.kind {
            EventKind::Failure => down = Some((e.t, e.value)),
            EventKind::Repair => {
                let (t, value) = down.take().unwrap();
                out.push(((t - up) / 60.0, (e.t - t) / 60.0, value));
                up = e.t;
            }
            _ => {}
        }
    }
    out
}

#[test]
fn a_share_of_the_failures_takes_a_long_repair_and_the_others_stay_as_they_were() {
    let before = failures(&simulate(json!({})));
    assert!(before.iter().all(|f| f.2.is_none()));
    let after = failures(&simulate(json!({"major_failure": {"probability": 0.2, "mttr_h": 30.0}})));
    let major: Vec<f64> = after.iter().filter_map(|f| f.2).collect();
    // the event says how long the repair takes
    assert!(after.iter().all(|f| f.2.is_none_or(|h| (h - f.1).abs() < 1e-6)));
    let (n, k) = (after.len() as f64, major.len() as f64);
    assert!((k / n - 0.2).abs() < 3.0 * (0.16 / n).sqrt(), "{k} of {n}");
    // cv 0.5
    let mean = major.iter().sum::<f64>() / k;
    assert!((mean - 30.0).abs() < 3.0 * 15.0 / k.sqrt(), "{mean}");
    // failure by failure the times between failures, and the minor repairs, are the same draws
    for (a, b) in after.iter().zip(&before) {
        assert!((a.0 - b.0).abs() < 1e-6);
        assert!(a.2.is_some() || (a.1 - b.1).abs() < 1e-6);
    }
}

#[test]
fn only_a_tool_old_enough_is_damaged_and_a_pm_that_restores_it_prevents_it() {
    let major = json!({"probability": 1.0, "mttr_h": 30.0, "from_age_h": 24.0});
    let worn = failures(&simulate(json!({"major_failure": major})));
    // every failure after 24 h up, and no other
    assert!(worn.iter().all(|f| f.2.is_some() == (f.0 >= 24.0)));
    assert!(worn.iter().any(|f| f.2.is_some()) && worn.iter().any(|f| f.2.is_none()));
    let pm = |extra: Value| {
        let mut m = json!({"name": "m", "every_h": 20.0, "duration_h": 0.5});
        m.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        let found = failures(&simulate(json!({"major_failure": major, "pm": [m]})));
        assert!(!found.is_empty());
        found.iter().filter(|f| f.2.is_some()).count()
    };
    // failures at random: the PM prevents none of them, but no tool gets old
    assert_eq!(pm(json!({"as_good_as_new": true})), 0);
    // one that restores nothing leaves the tool its age
    assert!(pm(json!({})) > 0);
}
