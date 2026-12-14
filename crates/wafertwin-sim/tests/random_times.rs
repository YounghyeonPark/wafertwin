//! Random process times, PM durations and release intervals.

use std::collections::BTreeMap;

use serde_json::{Value, json};
use wafertwin_core::{EquipmentType, EventKind, Layout, ProductSpec, Registry, Route, Scenario, SimEvent, from_value};
use wafertwin_sim::{SimInput, run};

const MONTH_MIN: f64 = 30.0 * 24.0 * 60.0;

/// One product (a lot every `every` min) on one step of 10 min on tool G-01;
/// `product`, `step` and `eq` go into the product, the step and G's type.
fn simulate(every: f64, product: Value, step: Value, eq: Value, seed: u64) -> Vec<SimEvent> {
    simulate_moves(every, product, step, eq, seed, (1.0, 0.0))
}

/// [`simulate`] with moves of `transport.0` +/- `transport.1` minutes.
fn simulate_moves(
    every: f64,
    product: Value,
    step: Value,
    eq: Value,
    seed: u64,
    transport: (f64, f64),
) -> Vec<SimEvent> {
    let mut p = json!({"id": "P", "name": "P", "route_id": "R", "wafer_starts_per_month": 25.0 * MONTH_MIN / every});
    p.as_object_mut().unwrap().extend(product.as_object().unwrap().clone());
    let products: Vec<ProductSpec> = vec![from_value(p).unwrap()];
    let mut s = json!({"id": "S", "name": "S", "tool_group": "G", "process_time_min": 10.0});
    s.as_object_mut().unwrap().extend(step.as_object().unwrap().clone());
    let routes: BTreeMap<String, Route> =
        [("R".to_string(), from_value(json!({"id": "R", "steps": [s]})).unwrap())].into();
    let mut g = json!({"id": "G", "name": "G", "footprint_m": [2.0, 3.0]});
    g.as_object_mut().unwrap().extend(eq.as_object().unwrap().clone());
    let equipment: BTreeMap<String, EquipmentType> = [("G".to_string(), from_value(g).unwrap())].into();
    let groups = vec![from_value(json!({"id": "G", "equipment_type": "G", "count": 1})).unwrap()];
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
        let mut v = Scenario::new("random");
        v.horizon_h = 24.0 * 30.0;
        v.seed = seed;
        v.failures = false;
        v.transport_min = Some(transport.0);
        v.transport_offset_min = transport.1;
        v
    };
    let mut registry = Registry::new();
    wafertwin_sim::dispatch::register(&mut registry);
    let input = SimInput::new(&products, &routes, &groups, &layout, &scenario, &equipment);
    run(input, &registry).unwrap()
}

fn plain(seed: u64) -> Vec<SimEvent> {
    simulate(60.0, json!({}), json!({}), json!({}), seed)
}

/// Track-in to track-out of every job.
fn process_times(events: &[SimEvent]) -> Vec<f64> {
    let mut ins = BTreeMap::new();
    let mut out = Vec::new();
    for e in events {
        match e.kind {
            EventKind::TrackIn => {
                ins.insert(e.lot_id.clone(), e.t);
            }
            EventKind::TrackOut => out.push(e.t - ins[&e.lot_id]),
            _ => {}
        }
    }
    out
}

fn mean(xs: &[f64]) -> f64 {
    xs.iter().sum::<f64>() / xs.len() as f64
}

#[test]
fn process_times_are_uniform_around_the_mean() {
    let events = simulate(60.0, json!({}), json!({"process_time_offset_min": 4.0}), json!({}), 0);
    let times = process_times(&events);
    assert!(times.len() > 600);
    assert!(times.iter().all(|t| (6.0..=14.0).contains(t)), "{times:?}");
    assert!((mean(&times) - 10.0).abs() < 0.3, "mean {}", mean(&times));
    // both halves of the range occur
    assert!(times.iter().any(|&t| t < 7.0) && times.iter().any(|&t| t > 13.0));
    // the same seed gives the same run, another seed another one
    assert_eq!(simulate(60.0, json!({}), json!({"process_time_offset_min": 4.0}), json!({}), 0), events);
    assert_ne!(process_times(&simulate(60.0, json!({}), json!({"process_time_offset_min": 4.0}), json!({}), 1)), times);
}

#[test]
fn without_offsets_or_random_releases_nothing_changes() {
    let base = plain(5);
    assert!(process_times(&base).iter().all(|&t| t == 10.0));
    assert_eq!(
        simulate(60.0, json!({"release_dist": "constant"}), json!({"process_time_offset_min": 0.0}), json!({}), 5),
        base
    );
}

#[test]
fn exponential_releases_keep_the_mean_rate() {
    let events = simulate(60.0, json!({"release_dist": "exponential"}), json!({}), json!({}), 0);
    let t: Vec<f64> = events.iter().filter(|e| e.kind == EventKind::LotRelease).map(|e| e.t).collect();
    assert_eq!(t[0], 0.0);
    let gaps: Vec<f64> = t.windows(2).map(|w| w[1] - w[0]).collect();
    // 30 days at one lot an hour: about 720 lots; mean gap 60 min, spread like an exponential (CV 1)
    assert!((650..790).contains(&t.len()), "{} lots", t.len());
    let m = mean(&gaps);
    let sd = (gaps.iter().map(|g| (g - m).powi(2)).sum::<f64>() / gaps.len() as f64).sqrt();
    assert!((m - 60.0).abs() < 6.0 && (sd / m - 1.0).abs() < 0.15, "mean {m}, sd {sd}");
    // lots are named in release order as before
    let first = events.iter().find(|e| e.kind == EventKind::LotRelease).unwrap();
    assert_eq!(first.lot_id.as_deref(), Some("P-L00000"));
}

#[test]
fn pm_durations_are_uniform_around_the_mean() {
    let pm = json!({"pm": [{"name": "pm", "every_h": 24.0, "duration_h": 2.0, "duration_offset_h": 1.0}]});
    let events = simulate(60.0, json!({}), json!({}), pm, 0);
    let mut start = None;
    let mut lengths = Vec::new();
    for e in events.iter().filter(|e| e.kind == EventKind::ToolState) {
        match (e.state.as_deref(), start) {
            (Some("PM"), _) => start = Some(e.t),
            (_, Some(t0)) => {
                lengths.push((e.t - t0) / 60.0);
                start = None;
            }
            _ => {}
        }
    }
    assert!(lengths.len() >= 25, "{lengths:?}");
    assert!(lengths.iter().all(|h| (1.0..=3.0).contains(h)), "{lengths:?}");
    assert!(lengths.iter().any(|&h| h < 1.7) && lengths.iter().any(|&h| h > 2.3), "{lengths:?}");
}

#[test]
fn offsets_must_keep_times_positive() {
    let step = |o: f64| {
        from_value::<Route>(json!({"id": "R", "steps": [
            {"id": "S", "name": "S", "tool_group": "G", "process_time_min": 10.0, "process_time_offset_min": o}]}))
    };
    assert!(step(9.9).is_ok());
    assert!(step(10.0).is_err() && step(-1.0).is_err());
    let pm = |o: f64, every: f64| {
        from_value::<EquipmentType>(json!({"id": "G", "name": "G", "footprint_m": [2.0, 3.0],
            "pm": [{"name": "pm", "every_h": every, "duration_h": 2.0, "duration_offset_h": o}]}))
    };
    assert!(pm(1.0, 24.0).is_ok());
    assert!(pm(2.0, 24.0).is_err() && pm(1.0, 3.0).is_err());
    assert!(
        from_value::<ProductSpec>(json!({"id": "P", "name": "P", "route_id": "R",
        "wafer_starts_per_month": 1.0, "release_dist": "poisson"}))
        .is_err()
    );
}

/// Move start to move end of every lot.
fn move_times(events: &[SimEvent]) -> Vec<f64> {
    let mut starts = BTreeMap::new();
    let mut out = Vec::new();
    for e in events {
        match e.kind {
            EventKind::MoveStart => {
                starts.insert(e.lot_id.clone(), e.t);
            }
            EventKind::MoveEnd => out.push(e.t - starts[&e.lot_id]),
            _ => {}
        }
    }
    out
}

#[test]
fn transport_times_are_uniform_around_the_fixed_time() {
    // SMT2020: 7.5 +/- 2.5 min
    let events = simulate_moves(60.0, json!({}), json!({}), json!({}), 0, (7.5, 2.5));
    let times = move_times(&events);
    assert!(times.len() > 600);
    assert!(times.iter().all(|t| (5.0..=10.0).contains(t)), "{times:?}");
    assert!((mean(&times) - 7.5).abs() < 0.2, "mean {}", mean(&times));
    assert!(times.iter().any(|&t| t < 5.5) && times.iter().any(|&t| t > 9.5));
    // another seed draws other times
    let other = move_times(&simulate_moves(60.0, json!({}), json!({}), json!({}), 1, (7.5, 2.5)));
    assert_ne!(times, other);
    // without an offset every move takes the fixed time, as before
    let fixed = simulate_moves(60.0, json!({}), json!({}), json!({}), 0, (7.5, 0.0));
    assert!(move_times(&fixed).iter().all(|&t| t == 7.5));
}

#[test]
fn a_transport_offset_needs_a_smaller_fixed_time() {
    let check = |v: Value| from_value::<Scenario>(v).is_ok();
    assert!(check(json!({"id": "s", "transport_min": 7.5, "transport_offset_min": 2.5})));
    assert!(!check(json!({"id": "s", "transport_offset_min": 2.5})));
    assert!(!check(json!({"id": "s", "transport_min": 2.0, "transport_offset_min": 2.5})));
    assert!(!check(json!({"id": "s", "transport_min": 2.0, "transport_offset_min": -1.0})));
}
