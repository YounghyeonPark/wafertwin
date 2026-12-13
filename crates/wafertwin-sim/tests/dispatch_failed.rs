//! A dispatcher that fails (`Dispatcher::failed`, e.g. a Python plugin
//! that raised) stops the run with `SimError::DispatcherFailed`.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::json;
use wafertwin_core::plugins::{Dispatcher, QueueEntry};
use wafertwin_core::{Bay, EventKind, Layout, Placement, ProductSpec, Registry, Route, Scenario, SimEvent, from_value};
use wafertwin_sim::{SimError, SimInput, run};

const MONTH_MIN: f64 = 30.0 * 24.0 * 60.0;

/// Fails at its third decision.
struct Broken(AtomicUsize);

impl Dispatcher for Broken {
    fn pick(&self, _queue: &[QueueEntry], _now: f64) -> usize {
        self.0.fetch_add(1, Ordering::SeqCst);
        0
    }

    fn failed(&self) -> bool {
        self.0.load(Ordering::SeqCst) >= 3
    }
}

/// A line of steps `(group, minutes)`, one tool a group, fed one lot every
/// 20 minutes, 3 days.
fn line(steps: &[(&str, f64)], rule: &str) -> Result<Vec<SimEvent>, wafertwin_sim::SimError> {
    let products: Vec<ProductSpec> = vec![
        from_value(json!({"id": "P", "name": "P", "route_id": "R", "wafer_starts_per_month": 25.0 * MONTH_MIN / 20.0}))
            .unwrap(),
    ];
    let route: Vec<_> = steps
        .iter()
        .enumerate()
        .map(|(k, (g, m))| json!({"id": format!("s{k}"), "name": "s", "tool_group": g, "process_time_min": m}))
        .collect();
    let routes: BTreeMap<String, Route> =
        [("R".to_string(), from_value(json!({"id": "R", "steps": route})).unwrap())].into();
    let (mut groups, mut bays, mut placements) = (Vec::new(), Vec::new(), Vec::new());
    for (k, (g, _)) in steps.iter().enumerate() {
        groups.push(from_value(json!({"id": g, "equipment_type": g, "count": 1, "dispatch_rule": rule})).unwrap());
        bays.push({
            let mut v = Bay::default();
            v.id = g.to_string();
            v.x_m = 20.0 * k as f64;
            v.y_m = 0.0;
            v.width_m = 10.0;
            v.length_m = 20.0;
            v.faces = Default::default();
            v
        });
        placements.push({
            let mut v = Placement::default();
            v.tool_id = format!("{g}-01");
            v.tool_group = g.to_string();
            v.bay = g.to_string();
            v.x_m = 0.0;
            v.y_m = 0.0;
            v.rotation_deg = 0.0;
            v
        });
    }
    let layout = {
        let mut v = Layout::default();
        v.id = "l".into();
        v.site_id = "s".into();
        v.bays = bays;
        v.placements = placements;
        v.issues = vec![];
        v
    };
    let scenario = {
        let mut v = Scenario::new("dispatch");
        v.horizon_h = 72.0;
        v.failures = false;
        v.transport_min = Some(1.0);
        v
    };
    let mut registry = Registry::new();
    wafertwin_sim::register(&mut registry);
    registry.dispatchers.register("broken", |_| Ok(Box::new(Broken(AtomicUsize::new(0)))));
    let (equipment, recipes) = (BTreeMap::new(), BTreeMap::new());
    let input = {
        let mut v = SimInput::new(&products, &routes, &groups, &layout, &scenario, &equipment);
        v.recipes = &recipes;
        v
    };
    run(input, &registry)
}

#[test]
fn a_failed_dispatcher_stops_the_run() {
    let steps = [("A", 30.0)];
    assert!(line(&steps, "fifo").unwrap().iter().any(|e| e.kind == EventKind::LotShip));
    let err = line(&steps, "broken").unwrap_err();
    let SimError::DispatcherFailed { group, rule, t_min } = &err else { panic!("{err}") };
    assert_eq!((group.as_str(), rule.as_str()), ("A", "broken"));
    // the third job starts at the earliest at 60 min (one 30-min tool), long before the 72 h horizon
    assert!(*t_min >= 60.0 && *t_min < 200.0, "{t_min}");
    assert!(err.to_string().starts_with("tool group \"A\": dispatcher \"broken\" failed at t = "));
}
