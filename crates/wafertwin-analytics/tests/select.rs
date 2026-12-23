//! `select_failure_models`: the PM reading per key chosen by AIC.

use std::collections::BTreeMap;

use serde_json::{Value, json};
use wafertwin_analytics::{
    AnalyticsError, Criterion, FitOptions, PmClock, SelectOptions, SelectedFit, fit_failures_with,
    select_failure_models, select_failure_models_with,
};
use wafertwin_core::{EquipmentType, Layout, ProductSpec, Registry, Route, Scenario, SimEvent, from_value};
use wafertwin_sim::{SimInput, run};

/// 6 tools of type T (`eq` merged in, mean 100 h to failure) running a 30 min step, 240 days.
fn simulate(eq: Value) -> Vec<SimEvent> {
    let products: Vec<ProductSpec> = vec![
        from_value(
            json!({"id": "P", "name": "P", "route_id": "A", "wafer_starts_per_month": 25.0 * 720.0 * 6.0 * 0.8}),
        )
        .unwrap(),
    ];
    let route: Route = from_value(json!({"id": "A", "steps": [
        {"id": "A-1", "name": "process", "tool_group": "T", "process_time_min": 30.0}
    ]}))
    .unwrap();
    let routes = BTreeMap::from([("A".to_string(), route)]);
    let mut e = json!({"id": "T", "name": "T", "footprint_m": [2.0, 3.0], "mtbf_h": 100.0, "mttr_h": 2.0});
    e.as_object_mut().unwrap().extend(eq.as_object().unwrap().clone());
    let equipment = BTreeMap::from([("T".to_string(), from_value::<EquipmentType>(e).unwrap())]);
    let groups = vec![from_value(json!({"id": "T", "equipment_type": "T", "count": 6})).unwrap()];
    let layout = {
        let mut v = Layout::default();
        v.id = "l".into();
        v.site_id = "s".into();
        v
    };
    let scenario = {
        let mut v = Scenario::new("select");
        v.horizon_h = 24.0 * 240.0;
        v.seed = 3;
        v.transport_min = Some(1.0);
        v
    };
    let mut registry = Registry::new();
    wafertwin_sim::dispatch::register(&mut registry);
    run(SimInput::new(&products, &routes, &groups, &layout, &scenario, &equipment), &registry).unwrap()
}

fn select(eq: Value) -> SelectedFit {
    let mut s = select_failure_models(&simulate(eq), None).unwrap();
    assert_eq!(s.len(), 1);
    s.remove(0)
}

#[test]
fn a_restoring_pm_stops_the_clock_and_keeps_its_restoration() {
    let s = select(json!({"failure_dist": "weibull", "weibull_shape": 3.0,
        "pm": [{"name": "pm", "every_h": 48.0, "duration_h": 2.0, "restoration": 0.5}]}));
    assert_eq!(s.candidates.len(), 4);
    assert_eq!(s.fit.failures_in_pm, 0, "{s:?}");
    assert_eq!((s.chosen.pm_clock, s.chosen.fixed_restoration), (PmClock::Stops, None), "{s:?}");
    let [lo, hi] = s.fit.restoration_ci95.unwrap();
    assert!(lo <= 0.5 && 0.5 <= hi, "{s:?}");
    // the chosen one has the least AIC of all
    let least = s.candidates.iter().filter_map(|c| c.aic).fold(f64::INFINITY, f64::min);
    assert_eq!(s.chosen.aic, Some(least));
}

#[test]
fn failures_due_in_pms_rule_out_a_stopped_clock() {
    // PMs that restore nothing, a third of the time: failures fall in them
    let s = select(json!({"pm": [{"name": "pm", "every_h": 16.0, "duration_h": 8.0}]}));
    assert!(s.fit.failures_in_pm > 10, "{s:?}");
    for c in &s.candidates {
        assert_eq!(c.aic.is_some(), c.pm_clock == PmClock::Runs, "{c:?}");
        assert!(c.log_likelihood.is_some());
    }
    assert_eq!(s.chosen.pm_clock, PmClock::Runs, "{s:?}");
    // random failures: the fixed restoration (one parameter less) wins
    assert_eq!(s.chosen.fixed_restoration, Some(0.0), "{s:?}");
    let [lo, hi] = s.fit.shape_ci95.unwrap();
    assert!(lo <= 1.0 && 1.0 <= hi, "{s:?}");
}

#[test]
fn a_key_without_a_fit_keeps_the_first_candidate() {
    let s = select_failure_models(&[], None).unwrap();
    assert!(s.is_empty());
    let few = select(json!({"mtbf_h": 1e9}));
    assert!(few.candidates.iter().all(|c| c.aic.is_none()));
    assert_eq!((few.chosen.pm_clock, few.chosen.fixed_restoration), (PmClock::Stops, None));
}

#[test]
fn bic_charges_parameters_by_the_failures_seen() {
    let events = simulate(json!({"failure_dist": "weibull", "weibull_shape": 3.0,
        "pm": [{"name": "pm", "every_h": 48.0, "duration_h": 2.0, "restoration": 0.5}]}));
    let aic = select_failure_models(&events, None).unwrap().remove(0);
    let bic =
        select_failure_models_with(&events, None, &SelectOptions::default().with(|o| o.criterion = Criterion::Bic))
            .unwrap()
            .remove(0);
    assert_eq!((aic.criterion, bic.criterion), (Criterion::Aic, Criterion::Bic));
    // the same candidates, scored both ways
    assert_eq!(aic.candidates, bic.candidates);
    let n = aic.fit.failures as f64;
    for c in &bic.candidates {
        let (Some(a), Some(b), Some(ll)) = (c.aic, c.bic, c.log_likelihood) else { continue };
        let k = (a + 2.0 * ll) / 2.0;
        assert!((b - (k * n.ln() + -2.0 * ll)).abs() < 2e-3, "{c:?}");
    }
    let least = bic.candidates.iter().filter_map(|c| c.bic).fold(f64::INFINITY, f64::min);
    assert_eq!(bic.chosen.bic, Some(least));
    // a restoring PM still wins: the restoration is worth its price
    assert_eq!((bic.chosen.pm_clock, bic.chosen.fixed_restoration), (PmClock::Stops, None), "{bic:?}");
}

#[test]
fn a_known_restoration_leaves_only_the_two_clocks_at_it() {
    let events = simulate(json!({"failure_dist": "weibull", "weibull_shape": 3.0,
        "pm": [{"name": "pm", "every_h": 48.0, "duration_h": 2.0, "restoration": 0.5}]}));
    let known = BTreeMap::from([("T".to_string(), 0.5)]);
    let s =
        select_failure_models_with(&events, None, &SelectOptions::default().with(|o| o.restorations = known.clone()))
            .unwrap()
            .remove(0);
    let readings: Vec<_> = s.candidates.iter().map(|c| (c.pm_clock, c.fixed_restoration)).collect();
    assert_eq!(readings, [(PmClock::Stops, Some(0.5)), (PmClock::Runs, Some(0.5))]);
    // two parameters each, and the fit is the one at that restoration
    for c in &s.candidates {
        let (Some(a), Some(ll)) = (c.aic, c.log_likelihood) else { continue };
        assert!((a - (4.0 - 2.0 * ll)).abs() < 2e-3, "{c:?}");
    }
    assert_eq!(s.chosen.pm_clock, PmClock::Stops, "{s:?}");
    let at = fit_failures_with(&events, None, &FitOptions::default().with(|o| o.restorations = known)).unwrap();
    assert_eq!(s.fit, at[0]);
    assert_eq!(s.fit.restoration, Some(0.5));
    assert!(s.fit.restoration_ci95.is_none());
    // the per-key one wins over the common one; an unknown key is refused
    let both = FitOptions::default().with(|o| {
        o.restoration = Some(0.0);
        o.restorations = BTreeMap::from([("T".to_string(), 0.5)]);
    });
    assert_eq!(fit_failures_with(&events, None, &both).unwrap(), at);
    let stray = SelectOptions::default().with(|o| o.restorations = BTreeMap::from([("X".to_string(), 0.5)]));
    assert!(
        matches!(select_failure_models_with(&events, None, &stray), Err(AnalyticsError::UnknownKey(k)) if k == "X")
    );
}
