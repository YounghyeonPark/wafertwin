//! Failure models fitted to event streams (`fit_failures`): the simulator's
//! Weibull shape, scale and PM restoration come back within their intervals.

use std::collections::BTreeMap;

use serde_json::{Value, json};
use wafertwin_analytics::{FailureFit, fit_failures};
use wafertwin_core::{EquipmentType, EventKind, Layout, ProductSpec, Registry, Route, Scenario, SimEvent, from_value};
use wafertwin_sim::{SimInput, run};

/// `tools` tools of type T (`eq` merged in) running a 30 min step, 360 days.
fn simulate(eq: Value, tools: u32, seed: u64) -> Vec<SimEvent> {
    simulate_at(eq, tools, seed, 0.4, 360.0, "constant")
}

/// The same at a load, for some days, with constant or random releases.
fn simulate_at(eq: Value, tools: u32, seed: u64, load: f64, days: f64, release: &str) -> Vec<SimEvent> {
    let wsm = 25.0 * 720.0 * f64::from(tools) * 2.0 * load;
    let products: Vec<ProductSpec> = vec![
        from_value(json!({"id": "P", "name": "P", "route_id": "A", "wafer_starts_per_month": wsm,
            "release_dist": release}))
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
    let groups = vec![from_value(json!({"id": "T", "equipment_type": "T", "count": tools})).unwrap()];
    let layout = {
        let mut v = Layout::default();
        v.id = "l".into();
        v.site_id = "s".into();
        v
    };
    let scenario = {
        let mut v = Scenario::new("fit");
        v.horizon_h = 24.0 * days;
        v.seed = seed;
        v.transport_min = Some(1.0);
        v
    };
    let mut registry = Registry::new();
    wafertwin_sim::dispatch::register(&mut registry);
    let input = SimInput::new(&products, &routes, &groups, &layout, &scenario, &equipment);
    run(input, &registry).unwrap()
}

fn fit(eq: Value) -> FailureFit {
    let fits = fit_failures(&simulate(eq, 6, 1), None).unwrap();
    assert_eq!(fits.len(), 1);
    fits.into_iter().next().unwrap()
}

fn within(x: f64, ci: [f64; 2]) -> bool {
    ci[0] <= x && x <= ci[1]
}

/// Weibull scale of mean 100 h at shape `k`.
fn scale(k: f64) -> f64 {
    100.0 / wafertwin_numeric::gamma(1.0 + 1.0 / k)
}

#[test]
fn without_pms_the_weibull_comes_back() {
    let f = fit(json!({"failure_dist": "weibull", "weibull_shape": 3.0}));
    assert_eq!((f.tools, f.pms, f.restoration), (6, 0, None));
    assert!(f.failures > 400, "{f:?}");
    let (k, ci) = (f.shape.unwrap(), f.shape_ci95.unwrap());
    assert!(within(3.0, ci) && (k - 3.0).abs() < 0.3, "{f:?}");
    assert!((f.scale_h.unwrap() / scale(3.0) - 1.0).abs() < 0.05, "{f:?}");
}

#[test]
fn random_failures_have_shape_one_and_leave_restoration_open() {
    let f = fit(json!({"pm": [{"name": "pm", "every_h": 48.0, "duration_h": 1.0, "restoration": 0.5}]}));
    assert!(f.pms > 500, "{f:?}");
    assert!(within(1.0, f.shape_ci95.unwrap()), "{f:?}");
    // with no memory a PM changes nothing: about any restoration fits
    let ci = f.restoration_ci95.unwrap();
    assert!(ci[1] - ci[0] > 0.5, "{f:?}");
}

#[test]
fn a_half_restoring_pm_comes_back_as_a_half() {
    let pm = |r: f64| {
        json!({"failure_dist": "weibull", "weibull_shape": 3.0,
               "pm": [{"name": "pm", "every_h": 48.0, "duration_h": 1.0, "restoration": r}]})
    };
    for r in [0.5, 1.0] {
        let f = fit(pm(r));
        let (est, ci) = (f.restoration.unwrap(), f.restoration_ci95.unwrap());
        assert!(within(r, ci) && (est - r).abs() < 0.2, "r {r}: {f:?}");
        assert!(within(3.0, f.shape_ci95.unwrap()), "r {r}: {f:?}");
    }
}

#[test]
fn a_hand_made_history_gives_the_closed_form() {
    // one tool: failures at ages 10 h and 30 h (repair 1 h between), then 9 h to the end
    let ev = |t: f64, kind: EventKind| SimEvent::new(t * 60.0, kind).with(|e| e.tool_id = Some("T-01".into()));
    let events = [
        ev(0.0, EventKind::ToolState),
        ev(10.0, EventKind::Failure),
        ev(11.0, EventKind::Repair),
        ev(41.0, EventKind::Failure),
        ev(42.0, EventKind::Repair),
        ev(51.0, EventKind::ToolState),
    ];
    let f = &fit_failures(&events, None).unwrap()[0];
    assert_eq!((f.key.as_str(), f.failures, f.exposure_h, f.restoration), ("T", 2, 49.0, None));
    // at the fitted shape the scale is (sum x^k / failures)^(1/k)
    let k = f.shape.unwrap();
    let a = 10f64.powf(k) + 30f64.powf(k) + 9f64.powf(k);
    assert!((f.scale_h.unwrap() - (a / 2.0).powf(1.0 / k)).abs() < 0.01, "{f:?}");
}

#[test]
fn tools_map_to_keys() {
    let ev = |t: f64, tool: &str, kind| SimEvent::new(t, kind).with(|e| e.tool_id = Some(tool.into()));
    let (up, failure) = (EventKind::ToolState, EventKind::Failure);
    let events = [ev(0.0, "A-1", up), ev(0.0, "B-1", up), ev(5.0, "A-1", failure), ev(6.0, "B-1", failure)];
    let map = BTreeMap::from([("A-1".to_string(), "X".to_string()), ("B-1".to_string(), "X".to_string())]);
    let fits = fit_failures(&events, Some(&map)).unwrap();
    assert_eq!((fits.len(), fits[0].key.as_str(), fits[0].tools, fits[0].failures), (1, "X", 2, 2));
    let partial = BTreeMap::from([("A-1".to_string(), "X".to_string())]);
    assert!(fit_failures(&events, Some(&partial)).is_err());
}

#[test]
fn back_to_back_pms_each_restore_their_share() {
    // two plans due together: the second starts as the first ends and takes
    // its share off the age the first left
    let pm = |name: &str| json!({"name": name, "every_h": 48.0, "duration_h": 1.0, "restoration": 0.5});
    let f = fit(json!({"failure_dist": "weibull", "weibull_shape": 3.0, "pm": [pm("a"), pm("b")]}));
    let (est, ci) = (f.restoration.unwrap(), f.restoration_ci95.unwrap());
    assert!(f.pms > 700 && within(0.5, ci) && (est - 0.5).abs() < 0.15, "{f:?}");
    assert!(within(3.0, f.shape_ci95.unwrap()), "{f:?}");
}

#[test]
fn a_pm_that_restores_nothing_ages_the_tool_when_its_clock_runs() {
    use wafertwin_analytics::{FitOptions, PmClock, fit_failures_with};
    // the simulator's clock runs through a PM without restoration: 8 h of every 56
    let events = simulate(
        json!({"failure_dist": "weibull", "weibull_shape": 3.0,
               "pm": [{"name": "pm", "every_h": 48.0, "duration_h": 8.0}]}),
        6,
        1,
    );
    let with = |c: PmClock| {
        fit_failures_with(&events, None, &FitOptions::default().with(|o| o.pm_clock = c)).unwrap().remove(0)
    };
    let runs = with(PmClock::Runs);
    assert!(within(3.0, runs.shape_ci95.unwrap()), "{runs:?}");
    assert!((runs.scale_h.unwrap() / scale(3.0) - 1.0).abs() < 0.05, "{runs:?}");
    assert!(runs.restoration_ci95.unwrap()[0] == 0.0 && runs.restoration.unwrap() < 0.05, "{runs:?}");
    // stopped, the PM's hours are lost: a steeper, shorter life and a restoration that is not there
    let stops = with(PmClock::Stops);
    assert_eq!(stops, fit_failures(&events, None).unwrap().remove(0));
    assert!(!within(3.0, stops.shape_ci95.unwrap()), "{stops:?}");
    assert!(stops.scale_h.unwrap() < 0.8 * scale(3.0) && stops.restoration_ci95.unwrap()[0] > 0.0, "{stops:?}");
    assert_eq!((runs.failures, runs.pms), (stops.failures, stops.pms));
    assert!(runs.exposure_h > stops.exposure_h);
}

#[test]
fn a_failure_shown_at_a_pms_end_was_due_somewhere_in_it() {
    use wafertwin_analytics::{FitOptions, PmClock, fit_failures_with};
    // 8 h PMs every 16 h of running: a third of the time in PM
    let events = simulate(
        json!({"failure_dist": "weibull", "weibull_shape": 3.0,
               "pm": [{"name": "pm", "every_h": 16.0, "duration_h": 8.0}]}),
        6,
        1,
    );
    let runs =
        &fit_failures_with(&events, None, &FitOptions::default().with(|o| o.pm_clock = PmClock::Runs)).unwrap()[0];
    // read as failed at the PM's end, the shape came out at 3.8 for 8 h of every 32
    assert!(within(3.0, runs.shape_ci95.unwrap()) && (runs.shape.unwrap() - 3.0).abs() < 0.2, "{runs:?}");
    assert!((runs.scale_h.unwrap() / scale(3.0) - 1.0).abs() < 0.05, "{runs:?}");
    assert!(runs.restoration.unwrap() < 0.05, "{runs:?}");
}

#[test]
fn a_known_restoration_gives_the_shape_interval_its_coverage() {
    use wafertwin_analytics::{FitOptions, fit_failures_with};
    let eq = json!({"pm": [{"name": "pm", "every_h": 48.0, "duration_h": 1.0, "restoration": 0.5}]});
    let fixed = FitOptions::default().with(|o| o.restoration = Some(0.5));
    // exponential failures: shape 1, the restoration only a nuisance
    let fits: Vec<(FailureFit, FailureFit)> = std::thread::scope(|s| {
        let handles: Vec<_> = (0..40)
            .map(|seed| {
                let (eq, fixed) = (&eq, &fixed);
                s.spawn(move || {
                    let events = simulate(eq.clone(), 3, seed);
                    let a = fit_failures(&events, None).unwrap().remove(0);
                    (a, fit_failures_with(&events, None, fixed).unwrap().remove(0))
                })
            })
            .collect();
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    });
    let (mut fitted_out, mut fixed_out) = (0, 0);
    for (a, b) in &fits {
        fitted_out += usize::from(!within(1.0, a.shape_ci95.unwrap()));
        fixed_out += usize::from(!within(1.0, b.shape_ci95.unwrap()));
        assert_eq!((b.restoration, b.restoration_ci95), (Some(0.5), None), "{b:?}");
        // the one-sided test at 2.5 % rejects where the interval lies above 1
        let p = b.ageing_p.unwrap();
        assert!((0.0..=1.0).contains(&p));
        if (p - 0.025).abs() > 1e-3 {
            assert_eq!(p < 0.025, b.shape_ci95.unwrap()[0] > 1.0, "{b:?}");
        }
    }
    let small = fits.iter().filter(|(_, b)| b.ageing_p.unwrap() < 0.05).count();
    let fitted_small = fits.iter().filter(|(a, _)| a.ageing_p.unwrap() < 0.05).count();
    eprintln!("p < 0.05: fitted {fitted_small}, fixed {small} of 40");
    assert!(small <= 6, "{small} of 40 below 0.05");
    eprintln!("outside: fitted {fitted_out}, fixed {fixed_out} of 40");
    assert!(fixed_out < fitted_out && fixed_out <= 4, "fitted {fitted_out}, fixed {fixed_out}");
}

#[test]
fn wear_out_gives_a_small_ageing_p_and_random_failures_do_not() {
    let worn = fit(json!({"failure_dist": "weibull", "weibull_shape": 2.0}));
    assert!(worn.ageing_p.unwrap() < 1e-4, "{worn:?}");
    let young = fit(json!({"failure_dist": "weibull", "weibull_shape": 0.6}));
    assert!(young.ageing_p.unwrap() > 0.99, "{young:?}");
    // fewer than 2 failures: no fit, no test
    let events = simulate(json!({"mtbf_h": 1e9}), 1, 0);
    assert_eq!(fit_failures(&events, None).unwrap()[0].ageing_p, None);
}

#[test]
fn a_fixed_restoration_changes_nothing_without_pms_and_is_clamped() {
    use wafertwin_analytics::{FitOptions, fit_failures_with};
    let events = simulate(json!({"failure_dist": "weibull", "weibull_shape": 3.0}), 3, 1);
    let plain = fit_failures(&events, None).unwrap();
    for r in [Some(0.3), Some(f64::NAN), None] {
        let o = FitOptions::default().with(|o| o.restoration = r);
        assert_eq!(fit_failures_with(&events, None, &o).unwrap(), plain);
    }
    let pm = simulate(
        json!({"failure_dist": "weibull", "weibull_shape": 3.0,
        "pm": [{"name": "pm", "every_h": 48.0, "duration_h": 1.0, "restoration": 0.5}]}),
        3,
        1,
    );
    let at = |r: f64| fit_failures_with(&pm, None, &FitOptions::default().with(|o| o.restoration = Some(r))).unwrap();
    assert_eq!(at(7.0), at(1.0));
    assert_eq!(at(-1.0)[0].restoration, Some(0.0));
    // fixed at the truth, the shape comes back
    assert!(within(3.0, at(0.5)[0].shape_ci95.unwrap()), "{:?}", at(0.5));
}

#[test]
fn a_planned_pm_interval_holds_its_availability_in_the_simulator() {
    use wafertwin_analytics::{PmAdvice, PmPlanOptions, compute, plan_pm};
    let wear = json!({"failure_dist": "weibull", "weibull_shape": 3.0, "mttr_h": 8.0});
    let f = fit(wear.clone());
    let plan = plan_pm(&f, &PmPlanOptions::new(8.0, 1.0).with(|o| o.restoration = Some(1.0)));
    assert_eq!(plan.advice, PmAdvice::Pm, "{plan:?}");
    let every = plan.every_h.unwrap();
    // shape 3, mean 100 h, 1 h PM against 8 h repairs: well before the mean
    assert!((25.0..90.0).contains(&every), "{plan:?}");
    let availability = |eq: Value| {
        let k = compute(&simulate(eq, 6, 2), None).unwrap();
        k.groups[0].availability
    };
    let mut pm = wear.clone();
    pm["pm"] = json!([{"name": "pm", "every_h": every, "duration_h": 1.0, "as_good_as_new": true}]);
    let (with, without) = (availability(pm), availability(wear));
    eprintln!("plan {:?} / {:?}, sim {with} / {without}", plan.availability, plan.availability_without);
    assert!((with - plan.availability.unwrap()).abs() < 0.005, "{with} vs {plan:?}");
    assert!((without - plan.availability_without.unwrap()).abs() < 0.005, "{without} vs {plan:?}");
    assert!(with > without);
}

#[test]
fn random_failures_and_useless_pms_get_no_plan() {
    use wafertwin_analytics::{PmAdvice, PmPlanOptions, plan_pm};
    let random = fit(json!({}));
    assert_eq!(plan_pm(&random, &PmPlanOptions::new(2.0, 1.0)).advice, PmAdvice::NoAgeing);
    // ageing, but a PM that restores nothing only costs time
    let wear = fit(json!({"failure_dist": "weibull", "weibull_shape": 3.0}));
    let p = plan_pm(&wear, &PmPlanOptions::new(2.0, 1.0).with(|o| o.restoration = Some(0.0)));
    assert_eq!((p.advice, p.every_h), (PmAdvice::NoGain, None), "{p:?}");
    assert_eq!(p.availability, p.availability_without);
    // a PM as long as a repair does not pay at shape 3 either
    let p = plan_pm(&wear, &PmPlanOptions::new(2.0, 2.5).with(|o| o.restoration = Some(1.0)));
    assert_eq!(p.advice, PmAdvice::NoGain, "{p:?}");
}

#[test]
fn a_plan_for_a_group_shortens_its_wait_in_the_simulator() {
    use wafertwin_analytics::{PmAdvice, PmGroup, PmPlanOptions, compute, plan_pm};
    let wear = json!({"failure_dist": "weibull", "weibull_shape": 3.0, "mttr_h": 8.0});
    let f = fit(wear.clone());
    let plan = |g: Option<PmGroup>, pm_h: f64| {
        plan_pm(
            &f,
            &PmPlanOptions::new(8.0, pm_h).with(|o| {
                o.restoration = Some(1.0);
                o.group = g;
                o.cycles = 6000;
            }),
        )
    };
    let tool = plan(None, 2.0);
    assert!(tool.group.is_none() && tool.wait_h.is_none() && tool.wait_curve.is_empty());
    let group = |tools: u32, load: f64, together: bool| {
        let mut g = PmGroup::new(tools, load, 0.5);
        g.together = together;
        g
    };
    // one tool: long repairs make more wait than their hours say, so PMs come more often
    let one = plan(Some(group(1, 0.5, false)), 2.0);
    assert_eq!(one.advice, PmAdvice::Pm);
    assert!(one.every_h.unwrap() < 0.8 * tool.every_h.unwrap(), "{:?} {:?}", one.every_h, tool.every_h);
    // five tools at once: not worth it; one after another: it is
    let together = plan(Some(group(5, 0.5, true)), 2.0);
    let spread = plan(Some(group(5, 0.5, false)), 2.0);
    assert_eq!((together.advice, spread.advice), (PmAdvice::NoGain, PmAdvice::Pm));
    assert_eq!(together.wait_h, together.wait_h_without);
    assert!(spread.wait_h < spread.wait_h_without);
    // more work than the tools can do: the most availability, no wait to tell
    let over = plan(Some(group(2, 0.97, false)), 2.0);
    assert_eq!((over.advice, over.wait_h, over.wait_h_without), (PmAdvice::Pm, None, None));
    assert!((over.availability.unwrap() - tool.availability.unwrap()).abs() < 0.01);
    // jobs that come evenly wait less
    let mut even = group(1, 0.5, false);
    even.variation = 0.3;
    assert!(plan(Some(even), 2.0).wait_h < one.wait_h);
    // a group that is none is left out
    assert_eq!(plan(Some(group(0, 0.5, false)), 2.0), tool);

    // the simulator: one tool, releases at random, 4 seeds of two years
    let wait = |every: Option<f64>| {
        let mut eq = wear.clone();
        if let Some(h) = every {
            eq["pm"] = json!([{"name": "pm", "every_h": h, "duration_h": 2.0, "as_good_as_new": true}]);
        }
        let runs = (0..4).map(|seed| {
            let events = simulate_at(eq.clone(), 1, seed, 0.5, 720.0, "exponential");
            compute(&events, None).unwrap().groups[0].mean_queue_min / 60.0
        });
        runs.sum::<f64>() / 4.0
    };
    let (with, by_tool, without) = (wait(one.every_h), wait(tool.every_h), wait(None));
    eprintln!("group {with} ({:?}), tool {by_tool}, none {without} ({:?})", one.wait_h, one.wait_h_without);
    assert!(with < by_tool && by_tool < without);
    for (sim, plan) in [(with, one.wait_h.unwrap()), (without, one.wait_h_without.unwrap())] {
        assert!((sim / plan - 1.0).abs() < 0.25, "{sim} {plan}");
    }
}
