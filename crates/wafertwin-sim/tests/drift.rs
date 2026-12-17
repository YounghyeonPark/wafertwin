//! Process drift and run-to-run control (ADR 0009): rework grows with the
//! days since a tool's renewal, less what APC cancels.

use std::collections::BTreeMap;

use serde_json::{Value, json};
use wafertwin_core::{EquipmentType, EventKind, Layout, ProductSpec, Registry, Route, Scenario, SimEvent, from_value};
use wafertwin_sim::{SimInput, run};

const MONTH_MIN: f64 = 30.0 * 24.0 * 60.0;

/// A lot every hour through A (group G1, 10 min, equipment `eq` when given)
/// and M (metrology, 5 min, rework back to A with base probability `base`),
/// one tool each, no failures, 1 min moves, 20 days.
fn simulate(eq: Option<Value>, base: f64, seed: u64) -> Vec<SimEvent> {
    let products: Vec<ProductSpec> = vec![
        from_value(json!({"id": "P", "name": "P", "route_id": "R", "wafer_starts_per_month": 25.0 * MONTH_MIN / 60.0}))
            .unwrap(),
    ];
    let mut m = json!({"id": "M", "name": "M", "tool_group": "M", "process_time_min": 5.0, "rework_to": "A"});
    if base > 0.0 {
        m["rework_probability"] = json!(base);
    }
    let route: Route = from_value(json!({"id": "R", "steps": [
        {"id": "A", "name": "A", "tool_group": "G1", "process_time_min": 10.0}, m
    ]}))
    .unwrap();
    let routes: BTreeMap<String, Route> = [("R".to_string(), route)].into();
    let mut equipment: BTreeMap<String, EquipmentType> = BTreeMap::new();
    if let Some(mut e) = eq {
        e["id"] = json!("G1");
        e["name"] = json!("G1");
        e["footprint_m"] = json!([2.0, 2.0]);
        equipment.insert("G1".into(), from_value(e).unwrap());
    }
    let groups = ["G1", "M"]
        .iter()
        .map(|g| from_value(json!({"id": g, "equipment_type": g, "count": 1})).unwrap())
        .collect::<Vec<_>>();
    let layout = {
        let mut v = Layout::default();
        v.id = "l".into();
        v.site_id = "s".into();
        v
    };
    let scenario = {
        let mut v = Scenario::new("drift");
        v.horizon_h = 24.0 * 20.0;
        v.seed = seed;
        v.failures = false;
        v.transport_min = Some(1.0);
        v
    };
    let mut registry = Registry::new();
    wafertwin_sim::dispatch::register(&mut registry);
    let input = SimInput::new(&products, &routes, &groups, &layout, &scenario, &equipment);
    run(input, &registry).unwrap()
}

fn reworks(events: &[SimEvent]) -> Vec<&SimEvent> {
    events.iter().filter(|e| e.kind == EventKind::Rework).collect()
}

/// Reworks per day in days [from, to).
fn rate(events: &[SimEvent], from: f64, to: f64) -> f64 {
    let n = reworks(events).iter().filter(|e| (from * 1440.0..to * 1440.0).contains(&e.t)).count();
    n as f64 / (to - from)
}

#[test]
fn rework_grows_with_the_days_since_the_tool_was_renewed() {
    // 2 % a day: ~4 % of the lots at day 2, ~36 % at day 18
    let events = simulate(Some(json!({"drift": {"rework_per_day": 0.02}})), 0.0, 0);
    let (early, late) = (rate(&events, 0.0, 4.0), rate(&events, 16.0, 20.0));
    assert!(late > 4.0 * early, "{early} a day early, {late} late");
    // each rework carries the probability drawn with, rising with time
    let p: Vec<f64> = reworks(&events).iter().map(|e| e.value.unwrap()).collect();
    assert!(p.windows(2).all(|w| w[0] <= w[1] + 1e-12), "{p:?}");
    let last = *reworks(&events).last().unwrap();
    assert!((last.value.unwrap() - 0.02 * last.t / 1440.0).abs() < 0.005, "{:?}", last.value);
}

#[test]
fn apc_cancels_its_share_of_the_drift() {
    let drift = |apc: f64| json!({"drift": {"rework_per_day": 0.02, "apc": apc}});
    let none = reworks(&simulate(Some(drift(0.0)), 0.0, 0)).len();
    let half = reworks(&simulate(Some(drift(0.5)), 0.0, 0)).len();
    assert!(none > 50, "{none}");
    assert!((half as f64) < 0.7 * none as f64 && half > 0, "{half} of {none}");
    assert!(reworks(&simulate(Some(drift(1.0)), 0.0, 0)).is_empty());
}

#[test]
fn a_pm_renews_the_process() {
    let drift = json!({"rework_per_day": 0.02});
    let free = reworks(&simulate(Some(json!({"drift": drift})), 0.0, 0)).len();
    let pm = json!({"drift": drift, "pm": [{"name": "clean", "every_h": 48.0, "duration_h": 1.0}]});
    let cleaned = reworks(&simulate(Some(pm), 0.0, 0)).len();
    // drift restarts every 2 days: ~2 % on average instead of ~20 %
    assert!(cleaned * 4 < free, "{cleaned} with PM, {free} without");
}

#[test]
fn the_cap_bounds_the_drift_but_not_the_base() {
    let events = simulate(Some(json!({"drift": {"rework_per_day": 1.0, "max_rework": 0.3}})), 0.0, 0);
    assert!(reworks(&events).iter().all(|e| e.value.unwrap() <= 0.3 + 1e-12));
    // a base above the cap stays
    let events = simulate(Some(json!({"drift": {"rework_per_day": 1.0, "max_rework": 0.1}})), 0.2, 0);
    assert!(reworks(&events).iter().all(|e| (e.value.unwrap() - 0.2).abs() < 1e-12));
}

#[test]
fn without_drift_rework_is_drawn_as_before() {
    // an equipment type without drift: the same events as without any
    let plain = simulate(None, 0.2, 3);
    assert_eq!(simulate(Some(json!({})), 0.2, 3), plain);
    assert!(reworks(&plain).iter().all(|e| e.value.is_none()));
    // and a loop without a base probability never reworks
    assert!(reworks(&simulate(None, 0.0, 3)).is_empty());
}

#[test]
fn drift_must_stay_a_probability() {
    for bad in [
        json!({"rework_per_day": 0.0}),
        json!({"rework_per_day": 0.1, "max_rework": 1.0}),
        json!({"rework_per_day": 0.1, "apc": 1.5}),
    ] {
        let e = json!({"id": "E", "name": "E", "footprint_m": [1.0, 1.0], "drift": bad});
        assert!(from_value::<EquipmentType>(e).is_err(), "{bad}");
    }
}

/// Times the tool of G1 went into a PM.
fn pms(events: &[SimEvent]) -> Vec<f64> {
    events
        .iter()
        .filter(|e| e.kind == EventKind::ToolState && e.state.as_deref() == Some("PM"))
        .filter(|e| e.tool_id.as_deref().is_some_and(|t| t.starts_with("G1")))
        .map(|e| e.t)
        .collect()
}

#[test]
fn a_drift_based_pm_keeps_the_drift_below_its_threshold() {
    let pm = json!({"name": "clean", "at_drift": 0.04, "duration_h": 1.0});
    let events = simulate(Some(json!({"drift": {"rework_per_day": 0.02}, "pm": [pm]})), 0.0, 0);
    // due every 2 days after the last PM ends: 9 in 20 days
    let t = pms(&events);
    assert_eq!(t.len(), 9, "{t:?}");
    assert!(t.windows(2).all(|w| (w[1] - w[0] - 49.0 * 60.0).abs() < 15.0), "{t:?}");
    let p: Vec<f64> = reworks(&events).iter().map(|e| e.value.unwrap()).collect();
    assert!(!p.is_empty() && p.iter().all(|&p| p < 0.041), "{p:?}");
}

#[test]
fn any_renewal_restarts_the_drift_based_pm() {
    // a daily PM renews the process before the drift reaches 0.04 (2 days)
    let plans = json!([
        {"name": "daily", "every_h": 24.0, "duration_h": 1.0},
        {"name": "clean", "at_drift": 0.04, "duration_h": 1.0}
    ]);
    let events = simulate(Some(json!({"drift": {"rework_per_day": 0.02}, "pm": plans})), 0.0, 0);
    let t = pms(&events);
    assert_eq!(t.len(), 20, "{t:?}");
    assert!(t.iter().all(|t| t % 1440.0 < 15.0), "only daily PMs: {t:?}");
    // with APC cancelling the drift it never falls due
    let pm = json!([{"name": "clean", "at_drift": 0.04, "duration_h": 1.0}]);
    let events = simulate(Some(json!({"drift": {"rework_per_day": 0.02, "apc": 1.0}, "pm": pm})), 0.0, 0);
    assert!(pms(&events).is_empty());
}

#[test]
fn a_drift_based_pm_needs_drift_and_one_trigger() {
    let eq = |e: Value| {
        let mut base = json!({"id": "E", "name": "E", "footprint_m": [1.0, 1.0]});
        base.as_object_mut().unwrap().extend(e.as_object().unwrap().clone());
        from_value::<EquipmentType>(base)
    };
    let pm = json!({"name": "c", "at_drift": 0.1, "duration_h": 1.0});
    assert!(eq(json!({"pm": [pm]})).is_err());
    assert!(eq(json!({"pm": [pm], "drift": {"rework_per_day": 0.1}})).is_ok());
    let both = json!({"name": "c", "at_drift": 0.1, "every_h": 10.0, "duration_h": 1.0});
    assert!(eq(json!({"pm": [both], "drift": {"rework_per_day": 0.1}})).is_err());
    let high = json!({"name": "c", "at_drift": 1.0, "duration_h": 1.0});
    assert!(eq(json!({"pm": [high], "drift": {"rework_per_day": 0.1}})).is_err());
}

#[test]
fn apc_as_a_lag_levels_the_drift_off() {
    // 2 % a day held at a 2-day lag: never above 4 %, close to it late on
    let drift = json!({"drift": {"rework_per_day": 0.02, "apc_lag_days": 2.0}});
    let events = simulate(Some(drift), 0.0, 0);
    let p: Vec<(f64, f64)> = reworks(&events).iter().map(|e| (e.t / 1440.0, e.value.unwrap())).collect();
    assert!(p.iter().all(|&(_, p)| p <= 0.04), "{p:?}");
    let (t, last) = *p.last().unwrap();
    let want = 0.04 * (1.0 - (-t / 2.0f64).exp());
    assert!((last - want).abs() < 1e-6 && last > 0.039, "{last} vs {want}");
    // fewer reworks than the uncontrolled drift (20 % a day x 20 days)
    let free = reworks(&simulate(Some(json!({"drift": {"rework_per_day": 0.02}})), 0.0, 0)).len();
    assert!(p.len() * 3 < free, "{} vs {free}", p.len());
}

#[test]
fn a_drift_based_pm_falls_due_on_the_lagged_drift() {
    let with = |at: f64| {
        let pm = json!({"name": "clean", "at_drift": at, "duration_h": 1.0});
        simulate(Some(json!({"drift": {"rework_per_day": 0.02, "apc_lag_days": 2.0}, "pm": [pm]})), 0.0, 0)
    };
    // the drift levels off at 0.04: a PM at 0.05 never falls due
    assert!(pms(&with(0.05)).is_empty());
    // 0.03 is reached -2 ln(1 - 0.75) = 2.77 days after each renewal
    let t = pms(&with(0.03));
    let gap = 2.0 * 4f64.ln() * 1440.0 + 60.0;
    assert!(t.len() >= 6 && t.windows(2).all(|w| (w[1] - w[0] - gap).abs() < 15.0), "{t:?}");
}

#[test]
fn apc_is_a_share_or_a_lag() {
    for bad in [
        json!({"rework_per_day": 0.1, "apc": 0.5, "apc_lag_days": 2.0}),
        json!({"rework_per_day": 0.1, "apc_lag_days": 0.0}),
    ] {
        let e = json!({"id": "E", "name": "E", "footprint_m": [1.0, 1.0], "drift": bad});
        assert!(from_value::<EquipmentType>(e).is_err(), "{bad}");
    }
}
