//! Look-ahead batching (`BatchPolicy::LookAhead`): a batch that is not full
//! starts at once unless waiting for the lots due takes fewer tool minutes
//! per lot.

use std::collections::{BTreeMap, HashMap};

use serde_json::json;
use wafertwin_core::{
    BatchPolicy, Bay, EventKind, Layout, Placement, ProductSpec, Registry, Route, Scenario, SimEvent, from_value,
};
use wafertwin_sim::{SimInput, run};

const MONTH_MIN: f64 = 30.0 * 24.0 * 60.0;

/// A line of steps `(group, tools, batch size, minutes)`; one lot every
/// `every` minutes; fixed 1-minute moves; 5 days.
fn simulate(steps: &[(&str, u32, u32, f64)], every: f64, max_wait: f64, policy: BatchPolicy) -> Vec<SimEvent> {
    simulate_ahead(steps, every, max_wait, policy, 1)
}

/// As `simulate`, looking `look_ahead_steps` steps back for lots due.
fn simulate_ahead(
    steps: &[(&str, u32, u32, f64)],
    every: f64,
    max_wait: f64,
    policy: BatchPolicy,
    look_ahead_steps: u32,
) -> Vec<SimEvent> {
    simulate_scenario(steps, every, max_wait, policy, look_ahead_steps, 0.0)
}

/// As `simulate_ahead`, with a weight of the lots' waiting.
fn simulate_scenario(
    steps: &[(&str, u32, u32, f64)],
    every: f64,
    max_wait: f64,
    policy: BatchPolicy,
    look_ahead_steps: u32,
    wait_weight: f64,
) -> Vec<SimEvent> {
    let products: Vec<ProductSpec> = vec![
        from_value(
            json!({"id": "P", "name": "P", "route_id": "R", "wafer_starts_per_month": 25.0 * MONTH_MIN / every}),
        )
        .unwrap(),
    ];
    let route: Vec<_> = steps
        .iter()
        .enumerate()
        .map(|(k, (g, _, b, m))| {
            json!({"id": format!("s{k}"), "name": "s", "tool_group": g, "process_time_min": m, "batch_size_lots": b})
        })
        .collect();
    let routes: BTreeMap<String, Route> =
        [("R".to_string(), from_value(json!({"id": "R", "steps": route})).unwrap())].into();
    let mut groups = Vec::new();
    let (mut bays, mut placements) = (Vec::new(), Vec::new());
    for (k, (g, n, _, _)) in steps.iter().enumerate() {
        if groups.iter().any(|tg: &wafertwin_core::ToolGroup| tg.id == *g) {
            continue;
        }
        groups.push(from_value(json!({"id": g, "equipment_type": g, "count": n})).unwrap());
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
        for t in 1..=*n {
            placements.push({
                let mut v = Placement::default();
                v.tool_id = format!("{g}-{t:02}");
                v.tool_group = g.to_string();
                v.bay = g.to_string();
                v.x_m = 0.0;
                v.y_m = 0.0;
                v.rotation_deg = 0.0;
                v
            });
        }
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
        let mut v = Scenario::new("batching");
        v.horizon_h = 120.0;
        v.failures = false;
        v.transport_min = Some(1.0);
        v.max_batch_wait_min = max_wait;
        v.batch_policy = policy;
        v.look_ahead_steps = look_ahead_steps;
        v.batch_wait_weight = wait_weight;
        v
    };
    let mut registry = Registry::new();
    wafertwin_sim::register(&mut registry);
    let (equipment, recipes) = (BTreeMap::new(), BTreeMap::new());
    let input = {
        let mut v = SimInput::new(&products, &routes, &groups, &layout, &scenario, &equipment);
        v.recipes = &recipes;
        v
    };
    run(input, &registry).unwrap()
}

/// Jobs at the tools of `group` (`{group}-NN`): lots per job.
fn jobs(events: &[SimEvent], group: &str) -> Vec<usize> {
    let mut by: BTreeMap<(String, u64), usize> = BTreeMap::new();
    for e in events.iter().filter(|e| e.kind == EventKind::TrackIn) {
        let tool = e.tool_id.as_deref().unwrap().to_string();
        if tool.starts_with(&format!("{group}-")) {
            *by.entry((tool, e.t.to_bits())).or_default() += 1;
        }
    }
    by.into_values().collect()
}

/// Mean minutes from queueing to track-in.
fn mean_queue(events: &[SimEvent]) -> f64 {
    let mut since: HashMap<(String, String), f64> = HashMap::new();
    let mut waits = Vec::new();
    for e in events {
        let key =
            (e.lot_id.as_deref().unwrap_or_default().to_string(), e.step_id.as_deref().unwrap_or_default().to_string());
        match e.kind {
            EventKind::Queue => drop(since.insert(key, e.t)),
            EventKind::TrackIn => waits.push(e.t - since[&key]),
            _ => {}
        }
    }
    waits.iter().sum::<f64>() / waits.len() as f64
}

fn mean(v: &[usize]) -> f64 {
    v.iter().sum::<usize>() as f64 / v.len() as f64
}

#[test]
fn a_batch_without_a_partner_in_sight_starts_at_once() {
    // a lot every 100 min, batches of 2 for 30 min, waits of up to 60 min:
    // the partner never comes in time, so max_wait only loses the 60 min
    let steps = [("WET", 1, 2, 30.0)];
    let plain = simulate(&steps, 100.0, 60.0, BatchPolicy::MaxWait);
    let ahead = simulate(&steps, 100.0, 60.0, BatchPolicy::LookAhead);
    assert!((mean_queue(&plain) - 60.0).abs() < 1.0, "{}", mean_queue(&plain));
    assert!(mean_queue(&ahead) < 1e-9, "{}", mean_queue(&ahead));
    assert!(jobs(&ahead, "WET").iter().all(|&n| n == 1));
}

#[test]
fn a_long_batch_waits_for_the_lots_to_be_released() {
    // a lot every 20 min, batches of 4 for 240 min (2 furnaces), waits of up
    // to 60 min: the next releases are due in time, so both fill the batches
    let steps = [("FURNACE", 2, 4, 240.0)];
    let plain = simulate(&steps, 20.0, 60.0, BatchPolicy::MaxWait);
    let ahead = simulate(&steps, 20.0, 60.0, BatchPolicy::LookAhead);
    assert!(mean(&jobs(&ahead, "FURNACE")) > 3.9, "{:?}", jobs(&ahead, "FURNACE"));
    assert_eq!(jobs(&plain, "FURNACE"), jobs(&ahead, "FURNACE"));
}

#[test]
fn a_batch_waits_for_lots_in_process_at_the_step_before() {
    // a lot every 10 min through A (2 tools, 25 min) to B (batches of 2 for
    // 120 min, 3 tools): when a lot reaches B its partner is in process at A,
    // due ~10 min later, which halves B's minutes per lot
    let steps = [("A", 2, 1, 25.0), ("B", 3, 2, 120.0)];
    let ahead = simulate(&steps, 10.0, 60.0, BatchPolicy::LookAhead);
    let b = jobs(&ahead, "B");
    assert!(mean(&b) > 1.9, "{b:?}");
    // with a 5-min job at B, waiting ~10 min for the partner costs more tool
    // time per lot ((10 + 5) / 2 > 5): B starts each lot at once
    let quick = simulate(&[("A", 2, 1, 25.0), ("B", 3, 2, 5.0)], 10.0, 60.0, BatchPolicy::LookAhead);
    assert!(jobs(&quick, "B").iter().all(|&n| n == 1), "{:?}", jobs(&quick, "B"));
}

#[test]
fn a_batch_waits_for_lots_two_steps_back_when_it_looks_that_far() {
    // a lot every 30 min through X (30 min) and A (5 min) to B (batches of 2
    // for 120 min): when a lot reaches B its partner is in process at X, two
    // steps back, due ~30 min later; (30 + 120) / 2 < 120 pays
    let steps = [("X", 1, 1, 30.0), ("A", 1, 1, 5.0), ("B", 3, 2, 120.0)];
    let one = simulate(&steps, 30.0, 60.0, BatchPolicy::LookAhead);
    let two = simulate_ahead(&steps, 30.0, 60.0, BatchPolicy::LookAhead, 2);
    // one step: nothing due at B in sight, a lot runs alone unless the
    // three tools are busy (1.33 lots a job)
    assert!(mean(&jobs(&one, "B")) < 1.4, "{:?}", jobs(&one, "B"));
    assert!(mean(&jobs(&two, "B")) > 1.9, "{:?}", jobs(&two, "B"));
    // the same lots through, B busy half as long
    let shipped = |ev: &[SimEvent]| ev.iter().filter(|e| e.kind == EventKind::LotShip).count();
    assert!(shipped(&two) + 2 >= shipped(&one), "{} vs {}", shipped(&two), shipped(&one));
}

#[test]
fn one_step_ahead_is_the_look_ahead_as_before() {
    let steps = [("A", 2, 1, 25.0), ("B", 3, 2, 120.0)];
    let a = simulate(&steps, 10.0, 60.0, BatchPolicy::LookAhead);
    let b = simulate_ahead(&steps, 10.0, 60.0, BatchPolicy::LookAhead, 1);
    assert_eq!(a, b);
    // further than the route is long: the same decisions as two steps
    let c = simulate_ahead(&steps, 10.0, 60.0, BatchPolicy::LookAhead, 2);
    let d = simulate_ahead(&steps, 10.0, 60.0, BatchPolicy::LookAhead, 9);
    assert_eq!(c, d);
}

#[test]
fn look_ahead_steps_need_the_look_ahead_policy() {
    let mut s = Scenario::new("s");
    s.look_ahead_steps = 2;
    let err = from_value::<Scenario>(serde_json::to_value(&s).unwrap()).unwrap_err().to_string();
    assert!(err.contains("look_ahead_steps needs batch_policy look_ahead"), "{err}");
}

/// Look-ahead over two steps (releases count at the second) with a wait weight.
fn simulate_weighted(steps: &[(&str, u32, u32, f64)], every: f64, weight: f64) -> Vec<SimEvent> {
    simulate_scenario(steps, every, 60.0, BatchPolicy::LookAhead, 2, weight)
}

#[test]
fn weighing_the_wait_starts_a_batch_sooner() {
    // B: 3 tools, batches of 2 for 120 min, a lot every 50 min: the
    // look-ahead (two steps: the next release counts) pairs each lot with
    // the next ((50 + 120) / 2 < 120); at
    // weight 1 the 50 min waited still pays ((170 + 50) / 2 = 110), at 2 it
    // does not (135): each lot starts at once
    let steps = [("A", 2, 1, 25.0), ("B", 3, 2, 120.0)];
    let (w0, w1, w2) = (
        simulate_weighted(&steps, 50.0, 0.0),
        simulate_weighted(&steps, 50.0, 1.0),
        simulate_weighted(&steps, 50.0, 2.0),
    );
    assert_eq!(w0, simulate_ahead(&steps, 50.0, 60.0, BatchPolicy::LookAhead, 2));
    assert!(mean(&jobs(&w0, "B")) > 1.9, "{:?}", jobs(&w0, "B"));
    assert!(mean(&jobs(&w1, "B")) > 1.9, "{:?}", jobs(&w1, "B"));
    assert!(jobs(&w2, "B").iter().all(|&n| n == 1), "{:?}", jobs(&w2, "B"));
    assert!(mean_queue(&w2) < mean_queue(&w0), "{} vs {}", mean_queue(&w2), mean_queue(&w0));
}

#[test]
fn a_wait_weight_needs_the_look_ahead() {
    let mut s = Scenario::new("s");
    s.batch_wait_weight = 1.0;
    let err = from_value::<Scenario>(serde_json::to_value(&s).unwrap()).unwrap_err().to_string();
    assert!(err.contains("batch_wait_weight needs batch_policy look_ahead"), "{err}");
}
