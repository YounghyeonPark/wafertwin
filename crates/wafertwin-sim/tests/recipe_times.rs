//! Recipe times: a timed recipe sets the process time from the job's wafers.

use std::collections::BTreeMap;

use serde_json::{Value, json};
use wafertwin_core::{EventKind, Layout, ProductSpec, Recipe, Registry, Route, Scenario, SimEvent, from_value};
use wafertwin_sim::{SimInput, run};

const MONTH_MIN: f64 = 30.0 * 24.0 * 60.0;

/// Products S (lots of 10 wafers) and L (25), a lot each every 2 h, on step
/// F (group F, one tool, batches of up to `batch` lots, 30 min in the step)
/// running recipe `R`.
fn simulate(recipe: Value, batch: u32, offset: f64) -> Vec<SimEvent> {
    let products: Vec<ProductSpec> = [("S", 10), ("L", 25)]
        .into_iter()
        .map(|(p, n)| {
            from_value(json!({"id": p, "name": p, "route_id": "R", "lot_size": n,
                "wafer_starts_per_month": f64::from(n) * MONTH_MIN / 120.0}))
            .unwrap()
        })
        .collect();
    let route: Route = from_value(json!({"id": "R", "steps": [{"id": "F", "name": "F", "tool_group": "F",
        "process_time_min": 30.0, "batch_size_lots": batch, "recipe_id": "R", "process_time_offset_min": offset}]}))
    .unwrap();
    let routes: BTreeMap<String, Route> = [("R".to_string(), route)].into();
    let mut r = json!({"id": "R", "equipment_type": "F", "phases": [{"name": "run", "duration": 1.0}]});
    r.as_object_mut().unwrap().extend(recipe.as_object().unwrap().clone());
    let recipes: BTreeMap<String, Recipe> = [("R".to_string(), from_value(r).unwrap())].into();
    let groups = vec![from_value(json!({"id": "F", "equipment_type": "F", "count": 1})).unwrap()];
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
        let mut v = Scenario::new("recipe");
        v.horizon_h = 24.0 * 3.0;
        v.failures = false;
        v.transport_min = Some(1.0);
        v.max_batch_wait_min = 200.0;
        v
    };
    let mut registry = Registry::new();
    wafertwin_sim::dispatch::register(&mut registry);
    let equipment = BTreeMap::new();
    let input = {
        let mut v = SimInput::new(&products, &routes, &groups, &layout, &scenario, &equipment);
        v.recipes = &recipes;
        v
    };
    run(input, &registry).unwrap()
}

/// (lots, minutes) of each job: from track-in to track-out.
fn jobs(events: &[SimEvent]) -> Vec<(Vec<String>, f64)> {
    let mut start: BTreeMap<&str, f64> = BTreeMap::new();
    let mut by_end: BTreeMap<(u64, u64), Vec<String>> = BTreeMap::new();
    for e in events {
        let lot = e.lot_id.as_deref().unwrap_or_default();
        match e.kind {
            EventKind::TrackIn => {
                start.insert(lot, e.t);
            }
            EventKind::TrackOut => {
                by_end.entry((start[lot].to_bits(), e.t.to_bits())).or_default().push(lot.to_string());
            }
            _ => {}
        }
    }
    by_end.into_iter().map(|((a, b), lots)| (lots, f64::from_bits(b) - f64::from_bits(a))).collect()
}

fn wafers(lots: &[String]) -> f64 {
    lots.iter().map(|l| if l.starts_with('S') { 10.0 } else { 25.0 }).sum()
}

#[test]
fn a_timed_recipe_sets_the_time_per_job_and_wafer() {
    let events = simulate(json!({"time_min": 5.0, "wafer_time_min": 1.0}), 1, 0.0);
    let jobs = jobs(&events);
    assert!(jobs.len() > 50);
    for (lots, min) in &jobs {
        assert_eq!(*min, 5.0 + wafers(lots), "{lots:?}");
    }
    // batches: the wafers of all lots count
    let batched = jobs_of(simulate(json!({"time_min": 5.0, "wafer_time_min": 1.0}), 2, 0.0));
    assert!(batched.iter().any(|(lots, _)| lots.len() == 2));
    for (lots, min) in &batched {
        assert_eq!(*min, 5.0 + wafers(lots), "{lots:?}");
    }
    // a fixed time only
    for (_, min) in jobs_of(simulate(json!({"time_min": 12.0}), 1, 0.0)) {
        assert_eq!(min, 12.0);
    }
}

fn jobs_of(events: Vec<SimEvent>) -> Vec<(Vec<String>, f64)> {
    jobs(&events)
}

#[test]
fn an_untimed_recipe_keeps_the_step_time() {
    for (_, min) in jobs_of(simulate(json!({}), 1, 0.0)) {
        assert_eq!(min, 30.0);
    }
}

#[test]
fn the_step_offset_spreads_the_recipe_time() {
    let jobs = jobs_of(simulate(json!({"wafer_time_min": 1.0}), 1, 4.0));
    let mut off_mean = false;
    for (lots, min) in &jobs {
        let mean = wafers(lots);
        assert!((min - mean).abs() <= 4.0 + 1e-9, "{lots:?} {min}");
        off_mean |= (min - mean).abs() > 0.1;
    }
    assert!(off_mean);
}

#[test]
fn recipes_check_their_times() {
    let recipe = |extra: Value| {
        let mut r = json!({"id": "R", "equipment_type": "F", "phases": [{"name": "run", "duration": 1.0}]});
        r.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        from_value::<Recipe>(r)
    };
    assert_eq!(recipe(json!({"time_min": 2.0, "wafer_time_min": 0.5})).unwrap().job_min(4), Some(4.0));
    assert_eq!(recipe(json!({})).unwrap().job_min(4), None);
    assert!(recipe(json!({"wafer_time_min": 0.0})).is_err());
    assert!(recipe(json!({"time_min": -1.0})).is_err());
}
