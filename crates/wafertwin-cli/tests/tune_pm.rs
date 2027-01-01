//! `tune_pm`: PM intervals searched by simulation.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use wafertwin_cli::{Knob, Objective, Options, PmTrial, PmTuning, scale_campaigns, scale_pm, tune_pm};
use wafertwin_core::{EquipmentType, from_value};

/// The mini fab with PMs: ETCH 2 h every 8 h (far too often), CMP 1 h a day.
fn spec(dir: &Path) -> PathBuf {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/minifab/fabspec.json");
    let mut spec: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    for eq in spec["equipment"].as_array_mut().unwrap() {
        match eq["id"].as_str().unwrap() {
            "ETCH" => eq["pm"] = json!([{"name": "clean", "every_h": 8.0, "duration_h": 2.0}]),
            "CMP" => eq["pm"] = json!([{"name": "pad", "every_h": 24.0, "duration_h": 1.0}]),
            _ => {}
        }
    }
    let out = dir.join("fabspec.json");
    std::fs::write(&out, spec.to_string()).unwrap();
    out
}

fn opts() -> Options {
    let mut v = Options::default();
    v.horizon_h = 24.0 * 14.0;
    v
}

#[test]
fn too_frequent_pms_are_stretched_or_dropped() {
    let dir = tempfile::tempdir().unwrap();
    let mut seen: Vec<PmTrial> = Vec::new();
    let tuned = tune_pm(&spec(dir.path()), &opts(), &PmTuning::default(), &mut |t| seen.push(t.clone())).unwrap();
    assert_eq!(seen, tuned.trials);
    let given = &tuned.trials[0];
    assert!(given.changed.is_none() && given.feasible);
    assert!(given.factors.keys().eq(["CMP", "ETCH"].iter()) && given.factors.values().all(|&f| f == 1.0));
    // ETCH (6 h a day on each of 3 tools) is visited first, then CMP
    assert_eq!(tuned.trials[1].changed.as_ref().unwrap().0, "ETCH");
    assert_eq!(tuned.trials.last().unwrap().changed.as_ref().unwrap().0, "CMP");
    // ETCH's PMs eat a quarter of its time: anything longer is better
    let best = &tuned.best;
    assert!(best.feasible && best.factors["ETCH"] != 1.0 && best.factors["ETCH"] != 0.5, "{best:?}");
    assert!(best.cycle_time_h.unwrap() < given.cycle_time_h.unwrap());
    // the best of CMP's round, which saw ETCH at its best
    let cmp_round = tuned.trials.iter().filter(|t| t.changed.as_ref().is_some_and(|c| c.0 == "CMP"));
    for t in cmp_round.filter(|t| t.feasible) {
        assert!(best.cycle_time_h <= t.cycle_time_h);
        assert_eq!(t.factors["ETCH"], best.factors["ETCH"]);
    }
    // the tuned types carry the best intervals
    let etch: &EquipmentType = &tuned.equipment["ETCH"];
    match best.factors["ETCH"] {
        0.0 => assert!(etch.pm.is_empty()),
        f => assert_eq!(etch.pm[0].every_h, Some(8.0 * f)),
    }
}

#[test]
fn a_bound_keeps_the_pms_and_is_tried_itself() {
    let dir = tempfile::tempdir().unwrap();
    let bounded = PmTuning::default().with(|t| {
        t.types = vec!["ETCH".into()];
        t.max_stretch = Some(1.8);
        t.passes = 2;
    });
    let tuned = tune_pm(&spec(dir.path()), &opts(), &bounded, &mut |_| {}).unwrap();
    // 0, 2 and 3 are tried once, at 1.8; the second pass finds nothing new past it
    let tried: Vec<f64> = tuned.trials[1..].iter().map(|t| t.factors["ETCH"]).collect();
    assert_eq!(tried[..4], [1.8, 0.5, 0.75, 1.5]);
    assert!(tried.iter().all(|&f| f <= 1.8));
    // the PMs eat a quarter of the time: as rare as allowed is best
    assert_eq!(tuned.best.factors["ETCH"], 1.8);
    assert_eq!(tuned.equipment["ETCH"].pm[0].every_h, Some(8.0 * 1.8));
    // a plan that would drop them stops at the bound too
    let planned = bounded.clone().with(|t| {
        t.from_plan = true;
        t.passes = 0;
    });
    let tuned = tune_pm(&spec(dir.path()), &opts(), &planned, &mut |_| {}).unwrap();
    assert!(tuned.trials[1].planned && tuned.trials[1].factors["ETCH"] == 1.8);
    for (tuning, what) in [
        (bounded.clone().with(|t| t.max_stretch = Some(0.9)), "at least 1"),
        (bounded.with(|t| t.knob = Knob::Campaigns), "PM intervals only"),
    ] {
        let e = tune_pm(&spec(dir.path()), &opts(), &tuning, &mut |_| {}).unwrap_err();
        assert!(e.to_string().contains(what), "{e}");
    }
}

#[test]
fn only_the_named_types_are_tuned() {
    let dir = tempfile::tempdir().unwrap();
    let tuning = PmTuning::default().with(|t| {
        t.types = vec!["CMP".into()];
        t.factors = vec![0.0, 2.0];
        t.confirm_seeds = 2;
    });
    let tuned = tune_pm(&spec(dir.path()), &opts(), &tuning, &mut |_| {}).unwrap();
    assert_eq!(tuned.trials.len(), 3);
    // confirmed on the seeds after the search's one
    let (given, best) = tuned.confirmed.as_ref().unwrap();
    assert_eq!(given.runs.iter().map(|r| r.seed).collect::<Vec<_>>(), [1, 2]);
    assert_eq!(best.runs.iter().map(|r| r.seed).collect::<Vec<_>>(), [1, 2]);
    assert!(given.feasible && given.changed.is_none() && best.factors == tuned.best.factors);
    assert!(tune_pm(&spec(dir.path()), &opts(), &PmTuning::default(), &mut |_| {}).unwrap().confirmed.is_none());
    assert!(tuned.trials.iter().all(|t| t.factors.keys().eq(["CMP"].iter())));
    // a type without such PMs is refused
    let bad = PmTuning::default().with(|t| t.types = vec!["LITHO".into()]);
    assert!(tune_pm(&spec(dir.path()), &opts(), &bad, &mut |_| {}).unwrap_err().to_string().contains("LITHO"));
}

#[test]
fn intervals_scale_and_short_ones_are_refused() {
    let eq: EquipmentType = from_value(json!({"id": "E", "name": "E", "footprint_m": [1.0, 1.0],
        "drift": {"rework_per_day": 0.01},
        "pm": [{"name": "t", "every_h": 10.0, "duration_h": 2.0},
               {"name": "w", "every_wafers": 25, "duration_h": 1.0},
               {"name": "d", "at_drift": 0.05, "duration_h": 1.0}]}))
    .unwrap();
    let x2 = scale_pm(&eq, 2.0).unwrap();
    assert_eq!((x2.pm[0].every_h, x2.pm[1].every_wafers, x2.pm[2].at_drift), (Some(20.0), Some(50), Some(0.05)));
    assert_eq!(scale_pm(&eq, 0.5).unwrap().pm[1].every_wafers, Some(13));
    // 2 h every 2 h does not fit
    assert!(scale_pm(&eq, 0.2).is_none());
    // 0 drops the time and wafer plans, not the drift one
    let off = scale_pm(&eq, 0.0).unwrap();
    assert_eq!(off.pm.iter().map(|m| m.name.as_str()).collect::<Vec<_>>(), ["d"]);
}

#[test]
fn a_change_is_kept_only_when_clearly_better() {
    let dir = tempfile::tempdir().unwrap();
    let tuning = PmTuning::default().with(|t| {
        t.factors = vec![0.5, 2.0];
        t.seeds = 2;
        t.max_seeds = 6;
    });
    let tuned = tune_pm(&spec(dir.path()), &opts(), &tuning, &mut |_| {}).unwrap();
    let lens: Vec<usize> = tuned.trials.iter().map(|t| t.runs.len()).collect();
    assert!(lens.iter().all(|&n| n % 2 == 0 && (2..=6).contains(&n)), "{lens:?}");
    // ETCH x 2 (PMs a quarter of its time -> an eighth) is clearly better
    let best = &tuned.best;
    assert_eq!(best.factors["ETCH"], 2.0, "{:?}", tuned.trials);
    let given = &tuned.trials[0];
    let n = best.runs.len();
    let cut: Vec<f64> =
        best.runs.iter().zip(&given.runs).map(|(b, g)| b.cycle_time_h.unwrap() - g.cycle_time_h.unwrap()).collect();
    assert!(cut.iter().all(|&c| c < 0.0), "{cut:?}");
    assert!(best.runs.iter().zip(&given.runs).all(|(b, g)| b.seed == g.seed) && given.runs.len() >= n);
    // ETCH x 0.5 doubles its PMs: clearly worse on the first two seeds
    let worse = tuned.trials.iter().find(|t| t.changed == Some(("ETCH".into(), 0.5))).unwrap();
    assert_eq!(worse.runs.len(), 2);
    // the confirmation starts after the most seeds any trial got
    let confirm = tuning.clone().with(|t| t.confirm_seeds = 1);
    let again = tune_pm(&spec(dir.path()), &opts(), &confirm, &mut |_| {}).unwrap();
    let most = again.trials.iter().map(|t| t.runs.len()).max().unwrap() as u64;
    assert_eq!(again.confirmed.unwrap().0.runs[0].seed, most);
}

#[test]
fn a_plan_drops_pms_that_restore_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let tuning = PmTuning::default().with(|t| {
        t.from_plan = true;
        t.passes = 0;
        t.confirm_seeds = 1;
    });
    let tuned = tune_pm(&spec(dir.path()), &opts(), &tuning, &mut |_| {}).unwrap();
    // the PMs as given, then the plan's
    assert_eq!(tuned.trials.len(), 2);
    let planned = &tuned.trials[1];
    assert!(planned.planned && planned.changed.is_none() && !tuned.trials[0].planned);
    // PMs without restoration only cost time: no plan keeps them
    assert!(tuned.plans.keys().eq(["CMP", "ETCH"].iter()), "{:?}", tuned.plans);
    assert!(planned.factors.values().all(|&f| f == 0.0), "{planned:?}");
    assert!(planned.cycle_time_h < tuned.trials[0].cycle_time_h);
    assert!(tuned.best.planned && tuned.equipment["ETCH"].pm.is_empty());
    assert!(tuned.confirmed.as_ref().unwrap().1.planned);
}

#[test]
fn a_plan_sets_the_interval_of_a_renewing_pm_and_the_search_goes_on_from_it() {
    let dir = tempfile::tempdir().unwrap();
    let path = spec(dir.path());
    let mut s: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    for eq in s["equipment"].as_array_mut().unwrap() {
        if eq["id"] == "ETCH" {
            eq["failure_dist"] = json!("weibull");
            eq["weibull_shape"] = json!(3.0);
            eq["mtbf_h"] = json!(30.0);
            eq["mttr_h"] = json!(8.0);
            eq["pm"] = json!([{"name": "clean", "every_h": 16.0, "duration_h": 1.0, "as_good_as_new": true}]);
        }
    }
    std::fs::write(&path, s.to_string()).unwrap();
    let mut o = opts();
    o.horizon_h = 24.0 * 60.0;
    let tuning = PmTuning::default().with(|t| {
        t.types = vec!["ETCH".into()];
        t.factors = vec![0.5, 2.0];
        t.from_plan = true;
    });
    let tuned = tune_pm(&path, &o, &tuning, &mut |_| {}).unwrap();
    let plan = &tuned.plans["ETCH"];
    assert_eq!(plan.advice, wafertwin_analytics::PmAdvice::Pm, "{plan:?}");
    let f = tuned.trials[1].factors["ETCH"];
    assert_eq!(f, plan.every_h.unwrap() / 16.0);
    // the factors multiply the planned one
    let tried: Vec<f64> = tuned.trials[2..].iter().map(|t| t.changed.as_ref().unwrap().1).collect();
    assert_eq!(tried, [0.5 * f, 2.0 * f]);
}

#[test]
fn a_plan_counts_wafers_at_the_rate_the_tools_processed_them() {
    let dir = tempfile::tempdir().unwrap();
    let path = spec(dir.path());
    let mut s: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    for eq in s["equipment"].as_array_mut().unwrap() {
        if eq["id"] == "ETCH" {
            eq["failure_dist"] = json!("weibull");
            eq["weibull_shape"] = json!(3.0);
            eq["mtbf_h"] = json!(30.0);
            eq["mttr_h"] = json!(8.0);
            eq["pm"] = json!([{"name": "clean", "every_wafers": 400, "duration_h": 1.0, "as_good_as_new": true}]);
        }
    }
    std::fs::write(&path, s.to_string()).unwrap();
    let mut o = opts();
    o.horizon_h = 24.0 * 60.0;
    let tuning = PmTuning::default().with(|t| {
        t.types = vec!["ETCH".into()];
        t.from_plan = true;
        t.passes = 0;
    });
    let tuned = tune_pm(&path, &o, &tuning, &mut |_| {}).unwrap();
    let plan = &tuned.plans["ETCH"];
    assert_eq!(plan.advice, wafertwin_analytics::PmAdvice::Pm, "{plan:?}");
    let rate = tuned.wafers_per_h["ETCH"];
    assert!(rate > 1.0 && rate < 200.0, "{rate}");
    // planned hours in wafers at that rate, over the 400 given
    let f = tuned.trials[1].factors["ETCH"];
    assert!((f - plan.every_h.unwrap() * rate / 400.0).abs() < 1e-12, "{f} vs {plan:?} at {rate}");
    let every = tuned.best.factors["ETCH"] * 400.0;
    assert_eq!(tuned.equipment["ETCH"].pm[0].every_wafers, Some(every.round() as u32));
}

/// The mini fab with LITHO's steps alternating setups A and B (30 min) in
/// campaigns of at least 8 runs.
fn campaign_spec(dir: &Path) -> PathBuf {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/minifab/fabspec.json");
    let mut spec: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    for route in spec["routes"].as_array_mut().unwrap() {
        let mut n = 0;
        for step in route["steps"].as_array_mut().unwrap() {
            if step["tool_group"] == "LITHO" {
                step["setup"] = json!(if n % 2 == 0 { "A" } else { "B" });
                n += 1;
            }
        }
    }
    for eq in spec["equipment"].as_array_mut().unwrap() {
        if eq["id"] == "LITHO" {
            eq["setup_changes"] = json!([
                {"to": "A", "setup_min": 30.0, "min_runs": 8},
                {"to": "B", "setup_min": 30.0, "min_runs": 8},
            ]);
        }
    }
    let out = dir.join("campaigns.json");
    std::fs::write(&out, spec.to_string()).unwrap();
    out
}

#[test]
fn campaigns_scale_by_their_minimal_runs() {
    let eq: EquipmentType = from_value(json!({
        "id": "X", "name": "X", "footprint_m": [1.0, 1.0],
        "setup_changes": [
            {"to": "A", "setup_min": 30.0, "min_runs": 8},
            {"from": "A", "to": "B", "setup_min": 5.0},
        ],
    }))
    .unwrap();
    assert!(Knob::Campaigns.tunable(&eq) && !Knob::PmIntervals.tunable(&eq));
    let runs = |f: f64| scale_campaigns(&eq, f).setup_changes.iter().map(|c| c.min_runs).collect::<Vec<_>>();
    assert_eq!(runs(1.0), [8, 1]);
    assert_eq!(runs(0.5), [4, 1]);
    assert_eq!(runs(1.5), [12, 1]);
    // no campaign: one run
    assert_eq!(runs(0.0), [1, 1]);
    assert_eq!(runs(0.05), [1, 1]);
    assert_eq!(Knob::Campaigns.scale(&eq, 2.0), Some(scale_campaigns(&eq, 2.0)));
}

#[test]
fn the_search_tunes_setup_campaigns_and_keeps_the_pms() {
    let dir = tempfile::tempdir().unwrap();
    let spec = campaign_spec(dir.path());
    let tuning = PmTuning::default().with(|t| {
        t.knob = Knob::Campaigns;
        // 0.06 and 0.1 both mean no campaign: tried once
        t.factors = vec![0.0, 0.06, 0.1, 0.25, 0.5, 2.0];
    });
    let tuned = tune_pm(&spec, &opts(), &tuning, &mut |_| {}).unwrap();
    assert!(tuned.trials[0].factors.keys().eq(["LITHO"].iter()));
    let tried: Vec<f64> = tuned.trials[1..].iter().map(|t| t.changed.as_ref().unwrap().1).collect();
    assert_eq!(tried, [0.0, 0.25, 0.5, 2.0]);
    // the best: the shortest feasible cycle time
    let ct = |t: &PmTrial| t.cycle_time_h.unwrap();
    let least = tuned.trials.iter().filter(|t| t.feasible).map(ct).fold(f64::INFINITY, f64::min);
    assert_eq!(ct(&tuned.best), least);
    let f = tuned.best.factors["LITHO"];
    let litho = &tuned.equipment["LITHO"];
    let want = ((8.0 * f).round() as u32).max(1);
    assert!(litho.setup_changes.iter().all(|c| c.min_runs == want), "{litho:?}");
    // the trials differ: campaigns change the runs
    assert!(tuned.trials.iter().any(|t| ct(t) != ct(&tuned.trials[0])));
    // types without a campaign, and plans, are refused
    let e = tune_pm(&spec, &opts(), &tuning.clone().with(|t| t.types = vec!["ETCH".into()]), &mut |_| {});
    assert!(e.unwrap_err().to_string().contains("setup campaign"));
    let e = tune_pm(&spec, &opts(), &tuning.with(|t| t.from_plan = true), &mut |_| {});
    assert!(e.unwrap_err().to_string().contains("PM intervals only"));
}

/// The mini fab whose ETCH wears out, scraps the lots a failure hits and is
/// as good as new after a 3 h PM every 48 h.
fn scrap_spec(dir: &Path) -> PathBuf {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/minifab/fabspec.json");
    let mut spec: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let etch = spec["equipment"].as_array_mut().unwrap().iter_mut().find(|e| e["id"] == "ETCH").unwrap();
    etch["failure_dist"] = json!("weibull");
    etch["weibull_shape"] = json!(4.0);
    etch["mtbf_h"] = json!(40.0);
    etch["mttr_h"] = json!(1.0);
    etch["scrap_on_failure"] = json!(1.0);
    etch["pm"] = json!([{"name": "clean", "every_h": 48.0, "duration_h": 3.0, "as_good_as_new": true}]);
    let out = dir.join("scrap.json");
    std::fs::write(&out, spec.to_string()).unwrap();
    out
}

#[test]
fn with_scrap_the_cycle_time_drops_pms_that_save_lots() {
    let dir = tempfile::tempdir().unwrap();
    let path = scrap_spec(dir.path());
    let mut opts = opts();
    opts.horizon_h = 720.0;
    let search = |objective: Objective, max_seeds: u32, min_gain: f64| {
        let tuning = PmTuning::default().with(|t| {
            t.types = vec!["ETCH".into()];
            t.factors = vec![0.0, 0.5, 2.0];
            t.max_loss = 0.05;
            t.seeds = 3;
            t.max_seeds = max_seeds;
            t.min_gain = min_gain;
            t.objective = objective;
        });
        tune_pm(&path, &opts, &tuning, &mut |_| {}).unwrap()
    };
    let (quick, full) = (search(Objective::CycleTime, 0, 0.0), search(Objective::Shipped, 0, 0.0));
    // the same runs, judged differently: without PMs the lots are fewer and faster
    let runs = |t: &wafertwin_cli::PmTuned| t.trials.iter().map(|t| t.runs.clone()).collect::<Vec<_>>();
    assert_eq!(runs(&quick), runs(&full));
    assert_eq!((quick.best.factors["ETCH"], full.best.factors["ETCH"]), (0.0, 0.5));
    let given = &full.trials[0];
    assert!(quick.best.shipped < given.shipped && given.shipped < full.best.shipped);
    assert!(quick.best.cycle_time_h < given.cycle_time_h && given.cycle_time_h < full.best.cycle_time_h);
    assert!(full.trials.iter().all(|t| t.shipped <= full.best.shipped));
    // seeds added until clear: the same choice; the least gain is a share of the lots
    assert_eq!(search(Objective::Shipped, 12, 0.0).best.factors["ETCH"], 0.5);
    let gain = full.best.shipped as f64 / given.shipped as f64 - 1.0;
    assert_eq!(search(Objective::Shipped, 0, 0.5 * gain).best.factors["ETCH"], 0.5);
    assert_eq!(search(Objective::Shipped, 0, 2.0 * gain).best.factors["ETCH"], 1.0);
    // lots first: dropping the PM is faster but clearly loses lots; twice as often clearly ships more
    let both = search(Objective::ShippedFirst, 12, 0.0);
    assert_eq!(both.best.factors["ETCH"], 0.5);
    // without --max-seeds the same intervals decide, on the three seeds
    let fixed = search(Objective::ShippedFirst, 0, 0.0);
    assert!(fixed.trials.iter().all(|t| t.runs.len() == 3) && fixed.best.factors["ETCH"] != 0.0);
    // both added up: what an hour is worth in lots decides, with and without more seeds
    let (lots, hours) =
        (full.best.shipped - quick.best.shipped, full.best.cycle_time_h.unwrap() - quick.best.cycle_time_h.unwrap());
    let even = lots as f64 / hours;
    for max_seeds in [0, 12] {
        let best = |w: f64, min_gain: f64| search(Objective::Worth(w), max_seeds, min_gain).best.factors["ETCH"];
        assert_eq!((best(0.1 * even, 0.0), best(10.0 * even, 0.0)), (0.5, 0.0));
        // the least gain is a share of the lots
        assert_eq!((best(1e-9, 0.5 * gain), best(1e-9, 2.0 * gain)), (0.5, 1.0));
    }
}

#[test]
fn shipped_first_falls_back_to_the_cycle_time() {
    // the PMs of the line without scrap restore nothing: fewer change no
    // lots to speak of, but the cycle time clearly falls
    let dir = tempfile::tempdir().unwrap();
    let search = |objective: Objective, seeds: u32| {
        let tuning = PmTuning::default().with(|t| {
            t.types = vec!["CMP".into()];
            t.factors = vec![0.0];
            t.seeds = seeds;
            t.max_seeds = 12;
            t.objective = objective;
        });
        tune_pm(&spec(dir.path()), &opts(), &tuning, &mut |_| {})
    };
    assert_eq!(search(Objective::Shipped, 3).unwrap().best.factors["CMP"], 1.0);
    assert_eq!(search(Objective::ShippedFirst, 3).unwrap().best.factors["CMP"], 0.0);
    let one = PmTuning::default().with(|t| t.objective = Objective::ShippedFirst);
    assert!(tune_pm(&spec(dir.path()), &opts(), &one, &mut |_| {}).unwrap_err().to_string().contains("two seeds"));
}

#[test]
fn a_plan_for_the_group_knows_whether_pms_are_staggered() {
    let dir = tempfile::tempdir().unwrap();
    let path = spec(dir.path());
    let mut s: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    for eq in s["equipment"].as_array_mut().unwrap() {
        if eq["id"] == "ETCH" {
            let wear = json!({"failure_dist": "weibull", "weibull_shape": 3.0, "mtbf_h": 30.0, "mttr_h": 8.0,
                "pm": [{"name": "clean", "every_h": 16.0, "duration_h": 1.0, "as_good_as_new": true}]});
            eq.as_object_mut().unwrap().extend(wear.as_object().unwrap().clone());
        }
    }
    std::fs::write(&path, s.to_string()).unwrap();
    let tuning = PmTuning::default().with(|t| {
        t.types = vec!["ETCH".into()];
        t.from_plan = true;
        t.plan_group = true;
        t.passes = 0;
    });
    let plan = |stagger: bool| {
        let o = opts().with(|o| {
            o.horizon_h = 24.0 * 60.0;
            o.pm_stagger = stagger;
        });
        let tuned = tune_pm(&path, &o, &tuning, &mut |_| {}).unwrap();
        let plan = tuned.plans["ETCH"].clone();
        if let Some(h) = plan.every_h {
            assert!((tuned.trials[1].factors["ETCH"] - h / 16.0).abs() < 1e-9);
        }
        plan
    };
    let (together, spread) = (plan(false), plan(true));
    let g = together.group.unwrap();
    assert!(g.together && g.tools == 3 && g.load > 0.1 && g.variation != 1.0, "{g:?}");
    assert!(!spread.group.unwrap().together);
    // PMs that stop one tool at a time may come more often
    assert!(spread.every_h.unwrap() < together.every_h.unwrap_or(f64::INFINITY), "{spread:?} {together:?}");
    let alone = tuning.with(|t| t.from_plan = false);
    let e = tune_pm(&path, &opts(), &alone, &mut |_| {}).unwrap_err();
    assert!(e.to_string().contains("needs from_plan"), "{e}");
}
