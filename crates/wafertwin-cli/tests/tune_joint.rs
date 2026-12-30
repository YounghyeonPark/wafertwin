//! `tune_joint`: PM intervals and the release-control limit in turn, and
//! equipment types given to a run.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use wafertwin_cli::{
    JointTrial, JointTuning, Objective, Options, equipment_from_json, run_example, scale_pm, tune_joint, tune_pm,
};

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

fn mean_of(runs: &[wafertwin_cli::Run]) -> f64 {
    runs.iter().map(|r| r.shipped as f64).sum::<f64>() / runs.len() as f64
}

fn opts() -> Options {
    let mut v = Options::default();
    v.horizon_h = 24.0 * 14.0;
    v
}

#[test]
fn each_round_can_start_the_pm_search_from_a_plan() {
    let dir = tempfile::tempdir().unwrap();
    let tuning = JointTuning::default().with(|t| {
        t.pm.from_plan = true;
        t.pm.passes = 0;
        t.rounds = 1;
    });
    let tuned = tune_joint(&spec(dir.path()), &opts(), &tuning, &mut |_| {}).unwrap();
    let pm = tuned.rounds[0].pm.as_ref().unwrap();
    // the PMs as given, then the plan's: neither restores, so both are dropped
    assert_eq!(pm.trials.len(), 2);
    assert!(pm.trials[1].planned && pm.trials[1].factors.values().all(|&f| f == 0.0));
    assert!(pm.best.planned && tuned.equipment["ETCH"].pm.is_empty() && tuned.equipment["CMP"].pm.is_empty());
}

#[test]
fn the_bound_on_the_pms_counts_from_the_spec_over_the_rounds() {
    let dir = tempfile::tempdir().unwrap();
    let mut tuning = JointTuning::default().with(|t| {
        t.pm.factors = vec![0.0, 1.5];
        t.rounds = 2;
        t.release.tolerance = 0.5;
        t.worths = vec![1.0];
    });
    let longest = |tuning: &JointTuning| {
        let tuned = tune_joint(&spec(dir.path()), &opts(), tuning, &mut |_| {}).unwrap();
        let of = |e: &std::collections::BTreeMap<String, wafertwin_core::EquipmentType>, id: &str| {
            e.get(id).map(|e| e.pm.first().and_then(|m| m.every_h))
        };
        let worth = &tuned.worths[0].equipment;
        (of(&tuned.equipment, "ETCH"), of(worth, "ETCH"), of(worth, "CMP"))
    };
    // without a bound ETCH's PMs go; with it they stay, however often a round stretches them
    assert_eq!(longest(&tuning).0, Some(None));
    tuning.pm.max_stretch = Some(2.0);
    let (etch, etch_worth, cmp_worth) = longest(&tuning);
    assert_eq!(etch, Some(Some(16.0)));
    for (found, given) in [(etch_worth, 8.0), (cmp_worth, 24.0)] {
        assert!(found.is_none_or(|h| h.is_some_and(|h| h <= 2.0 * given)), "{found:?}");
    }
}

#[test]
fn pms_then_the_limit_against_one_baseline() {
    let dir = tempfile::tempdir().unwrap();
    let tuning = JointTuning::default().with(|t| {
        t.pm.types = vec!["ETCH".into()];
        t.pm.factors = vec![0.5, 2.0];
        t.release.seeds = 2;
        t.pm.seeds = 2;
        t.confirm_seeds = 2;
    });
    let mut seen = Vec::new();
    let tuned = tune_joint(&spec(dir.path()), &opts(), &tuning, &mut |t| {
        seen.push(match t {
            JointTrial::Baseline(_) => "baseline".to_string(),
            JointTrial::Pm(r, _) => format!("pm {r}"),
            JointTrial::Release(r, _) => format!("release {r}"),
            _ => unreachable!(),
        });
    })
    .unwrap();
    assert_eq!(seen[0], "baseline");
    assert_eq!(tuned.baseline.limit, None);
    let mean = tuned.baseline.runs.iter().map(|r| r.shipped as f64).sum::<f64>() / 2.0;
    assert!((tuned.target_shipped - 0.99 * mean).abs() < 1e-9);
    // round 1: PMs without control, then the limit with them
    let first = &tuned.rounds[0];
    assert_eq!(first.limit_before, None);
    let pm = first.pm.as_ref().unwrap();
    assert_eq!(pm.best.factors["ETCH"], 2.0);
    assert!(pm.trials.iter().all(|t| t.feasible == (mean_of(&t.runs) >= tuned.target_shipped)));
    assert!(first.release.trials.iter().all(|t| t.feasible == (mean_of(&t.runs) >= tuned.target_shipped)));
    // round 2 starts at round 1's limit with its PMs (ETCH x 2 x factor)
    let second = &tuned.rounds[1];
    assert_eq!(second.limit_before, tuned.rounds[0].release.tightest.as_ref().and_then(|t| t.limit));
    assert!(seen.iter().any(|s| s == "pm 1"));
    let etch = &tuned.equipment["ETCH"];
    let found = second.pm.as_ref().unwrap().best.factors["ETCH"];
    assert_eq!(etch.pm[0].every_h, Some(16.0 * found));
    assert_eq!(tuned.limit, second.release.tightest.as_ref().and_then(|t| t.limit));
    assert!(tuned.best.feasible);
    // confirmed on the seeds after the search's
    let c = tuned.confirmed.as_ref().unwrap();
    for t in [&c.baseline, &c.limit_alone, &c.best] {
        assert_eq!(t.runs.iter().map(|r| r.seed).collect::<Vec<_>>(), [2, 3]);
    }
    assert_eq!(c.baseline.limit, None);
    assert_eq!((c.limit_alone.limit, c.best.limit), (tuned.limit, tuned.limit));
}

#[test]
fn trials_are_paired_with_the_baseline_seed_by_seed() {
    let dir = tempfile::tempdir().unwrap();
    let tuning = JointTuning::default().with(|t| {
        t.pm.types = vec!["ETCH".into()];
        t.pm.factors = vec![2.0];
        t.release.seeds = 2;
        t.pm.seeds = 2;
        t.rounds = 1;
        t.baseline_seeds = 4;
        t.confirm_seeds = 1;
    });
    let tuned = tune_joint(&spec(dir.path()), &opts(), &tuning, &mut |_| {}).unwrap();
    assert_eq!(tuned.baseline.runs.iter().map(|r| r.seed).collect::<Vec<_>>(), [0, 1, 2, 3]);
    assert!((tuned.target_shipped - 0.99 * mean_of(&tuned.baseline.runs)).abs() < 1e-9);
    let pm = tuned.rounds[0].pm.as_ref().unwrap();
    assert!(pm.trials.iter().all(|t| t.runs.len() == 2));
    // a trial on seeds 0, 1 against the baseline on seeds 0, 1, allowed 1 % of its mean on 0 .. 3
    let loss = 0.01 * mean_of(&tuned.baseline.runs);
    let paired = |runs: &[wafertwin_cli::Run]| mean_of(runs) - mean_of(&tuned.baseline.runs[..2]) >= -loss;
    assert!(pm.trials.iter().all(|t| t.feasible == paired(&t.runs)));
    assert!(tuned.rounds[0].release.trials.iter().all(|t| t.feasible == paired(&t.runs)));
    // confirmed after the baseline's seeds
    let c = tuned.confirmed.as_ref().unwrap();
    assert_eq!(c.best.runs.iter().map(|r| r.seed).collect::<Vec<_>>(), [4]);
}

#[test]
fn a_baseline_covers_every_seed_a_trial_may_get() {
    let dir = tempfile::tempdir().unwrap();
    let tuning = JointTuning::default().with(|t| {
        t.pm.types = vec!["ETCH".into()];
        t.pm.factors = vec![2.0];
        t.rounds = 1;
        t.release.seeds = 1;
        t.release.max_seeds = 3;
    });
    let tuned = tune_joint(&spec(dir.path()), &opts(), &tuning, &mut |_| {}).unwrap();
    assert_eq!(tuned.baseline.runs.len(), 3);
    // a search on its own refuses targets for fewer seeds than it may use
    let short = wafertwin_cli::Tuning::default().with(|t| {
        t.max_seeds = 3;
        t.target_by_seed = vec![100.0; 2];
    });
    let err = wafertwin_cli::tune_release_with(&spec(dir.path()), &opts(), &short, &mut |_| {}).unwrap_err();
    assert!(err.to_string().contains("2 targets by seed for up to 3 seeds"), "{err}");
}

#[test]
fn equipment_replaces_the_specs_after_the_plan() {
    let dir = tempfile::tempdir().unwrap();
    let spec = spec(dir.path());
    let tuned = tune_pm(&spec, &opts(), &wafertwin_cli::PmTuning::default(), &mut |_| {}).unwrap();
    let text = serde_json::to_string(&tuned.equipment).unwrap();
    let equipment = equipment_from_json(&text).unwrap();
    assert_eq!(equipment, tuned.equipment);
    // a run with them ships as the search's best
    let mut o = opts();
    o.equipment = equipment;
    let out = dir.path().join("out");
    let with = run_example(&spec, &out, &o).unwrap();
    let ct = with.kpis.mean_cycle_time_h.unwrap();
    assert!((ct - tuned.best.cycle_time_h.unwrap()).abs() < 1e-9, "{ct} vs {:?}", tuned.best.cycle_time_h);
    assert_eq!(with.tools, run_example(&spec, &dir.path().join("plain"), &opts()).unwrap().tools);
    // ids must match the spec's and their keys
    let etch = scale_pm(&tuned.equipment["ETCH"], 1.0).unwrap();
    let wrong = json!({"ETCHX": etch}).to_string();
    assert!(equipment_from_json(&wrong).unwrap_err().to_string().contains("ETCHX"));
    let mut bad = etch.clone();
    bad.id = "NOPE".into();
    let mut o = opts();
    o.equipment.insert("NOPE".into(), bad);
    assert!(run_example(&spec, &out, &o).unwrap_err().to_string().contains("NOPE"));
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
fn the_limit_does_not_spend_the_lots_the_pms_gained() {
    let dir = tempfile::tempdir().unwrap();
    let mut opts = opts();
    opts.horizon_h = 720.0;
    let search = |objective: Objective| {
        let tuning = JointTuning::default().with(|t| {
            t.pm.types = vec!["ETCH".into()];
            t.pm.factors = vec![0.5];
            t.pm.seeds = 3;
            t.pm.objective = objective;
            t.release.seeds = 3;
            t.rounds = 1;
        });
        tune_joint(&scrap_spec(dir.path()), &opts, &tuning, &mut |_| {}).unwrap()
    };
    let tuned = search(Objective::Shipped);
    let round = &tuned.rounds[0];
    assert_eq!(round.pm.as_ref().unwrap().best.factors["ETCH"], 0.5);
    let uncontrolled = mean_of(&round.release.trials[0].runs);
    assert!(uncontrolled > mean_of(&tuned.baseline.runs));
    assert!((tuned.target_shipped - 0.99 * uncontrolled).abs() < 1e-9);
    assert!(round.release.trials.iter().all(|t| t.feasible == (mean_of(&t.runs) >= tuned.target_shipped - 1e-9)));
    assert!(mean_of(&tuned.best.runs) >= tuned.target_shipped - 1e-9);
    // by cycle time the more frequent PM is not kept and the target stays the baseline's
    let quick = search(Objective::CycleTime);
    assert_eq!(quick.rounds[0].pm.as_ref().unwrap().best.factors["ETCH"], 1.0);
    assert!((quick.target_shipped - 0.99 * mean_of(&quick.baseline.runs)).abs() < 1e-9);
}

#[test]
fn each_worth_of_an_hour_gets_its_pms_and_limit() {
    let dir = tempfile::tempdir().unwrap();
    let spec = spec(dir.path());
    let base = JointTuning::default().with(|t| {
        t.pm.types = vec!["ETCH".into()];
        t.pm.factors = vec![0.5, 2.0];
        t.pm.seeds = 2;
        t.release.seeds = 2;
        t.release.tolerance = 0.2;
        t.baseline_seeds = 4;
        t.confirm_seeds = 3;
        t.rounds = 1;
    });
    let run = |worths: &[f64], seen: &mut Vec<(f64, bool)>| {
        tune_joint(&spec, &opts(), &base.clone().with(|t| t.worths = worths.to_vec()), &mut |t| match t {
            JointTrial::WorthPm(w, _) => seen.push((w, true)),
            JointTrial::WorthRelease(w, _) => seen.push((w, false)),
            _ => {}
        })
    };
    let mut seen = Vec::new();
    let plain = run(&[], &mut seen).unwrap();
    assert!(plain.worths.is_empty() && seen.is_empty());
    let tuned = run(&[1000.0, 0.01, 5.0, 0.01], &mut seen).unwrap();
    // the search itself is unchanged
    assert_eq!((&plain.rounds, &plain.best, &plain.confirmed), (&tuned.rounds, &tuned.best, &tuned.confirmed));
    assert_eq!(tuned.worths.iter().map(|p| p.worth).collect::<Vec<_>>(), [0.01, 5.0, 1000.0]);
    assert!([0.01, 5.0, 1000.0].iter().all(|&w| seen.contains(&(w, true)) && seen.iter().any(|s| s.0 == w)));
    let seeds = |g: &wafertwin_cli::SetGain| g.runs.iter().map(|r| r.seed).collect::<Vec<_>>();
    let value = |g: &wafertwin_cli::SetGain, w: f64| g.shipped + w * g.cycle_time_h.unwrap();
    for p in &tuned.worths {
        // every seed of the baseline, whatever the search used
        assert_eq!(seeds(&p.gain), [0, 1, 2, 3]);
        assert_eq!(seeds(p.confirmed.as_ref().unwrap()), [4, 5, 6]);
        let eps = 1e-6 * p.worth.max(1.0);
        assert!((p.value.unwrap().0 - value(&p.gain, p.worth)).abs() < eps);
        assert!(p.value.unwrap().0 >= 0.0, "as given is worth 0");
        for q in &tuned.worths {
            assert!(value(&q.gain, p.worth) <= value(&p.gain, p.worth) + eps);
        }
        assert!(p.gain.lead_time_h.is_some() && p.confirmed.as_ref().unwrap().lead_time_h.is_some());
        // only what differs from the spec
        assert!(p.equipment.keys().all(|id| id == "ETCH"));
        // a run with them gives the same figures
        let mut o = opts();
        o.equipment = p.equipment.clone();
        o.bottleneck_h = p.limit;
        let out = run_example(&spec, &dir.path().join("out"), &o).unwrap();
        assert_eq!(out.kpis.lots_shipped, p.gain.runs[0].shipped);
        assert_eq!(out.kpis.mean_cycle_time_h, p.gain.runs[0].cycle_time_h);
    }
    // the more an hour is worth, the tighter the limit; the target does not bound it
    let [low, _, high] = tuned.worths.as_slice() else { panic!() };
    assert!(high.limit.unwrap() < low.limit.unwrap_or(f64::INFINITY));
    assert!(mean_of(&high.gain.runs) < tuned.target_shipped);
    for w in tuned.worths.windows(2) {
        let g = &w[1].gain;
        assert!(g.more_h.unwrap() >= 0.0 && g.more_shipped <= 0.0);
        if let Some(x) = g.level {
            assert!(w[0].worth <= x && x <= w[1].worth, "{x}");
        }
    }
    assert!(run(&[0.0], &mut seen).unwrap_err().to_string().contains("positive number of lots"));
}

#[test]
fn the_limit_for_a_worth_is_as_good_as_a_dense_grid() {
    // CONWIP: every limit can be tried
    let dir = tempfile::tempdir().unwrap();
    let spec = spec(dir.path());
    let tuning = JointTuning::default().with(|t| {
        t.release.control = wafertwin_cli::Control::Conwip;
        t.pm.types = vec!["ETCH".into()];
        t.pm.factors = vec![1.0]; // nothing to try: the limit alone
        t.release.seeds = 3;
        t.pm.seeds = 3;
        t.worths = vec![20.0, 200.0];
    });
    let tuned = tune_joint(&spec, &opts(), &tuning, &mut |_| {}).unwrap();
    // simulations only: the PMs as given at each limit
    let grid: Vec<Vec<wafertwin_cli::Run>> = (1..=60)
        .map(|l| {
            let mut o = opts();
            o.conwip = Some(l);
            let only = wafertwin_cli::PmTuning::default().with(|t| (t.seeds, t.factors) = (3, vec![1.0]));
            tune_pm(&spec, &o, &only, &mut |_| {}).unwrap().trials.remove(0).runs
        })
        .collect();
    let given = &tuned.baseline.runs;
    for p in &tuned.worths {
        assert!(p.equipment.is_empty());
        let of = |runs: &[wafertwin_cli::Run]| {
            let d = runs.iter().zip(given);
            d.map(|(r, g)| {
                r.shipped as f64 - g.shipped as f64 + p.worth * (g.cycle_time_h.unwrap() - r.cycle_time_h.unwrap())
            })
            .sum::<f64>()
                / 3.0
        };
        let best = grid.iter().map(|g| of(g)).fold(0.0, f64::max);
        let found = p.value.unwrap().0;
        println!("worth {}: limit {:?}, {found} of {best}", p.worth, p.limit);
        assert!(found <= best + 1e-6);
        assert!(found >= 0.95 * best, "worth {}: {found} of {best}", p.worth);
    }
}

#[test]
fn an_hour_of_lead_time_is_not_bought_by_holding_lots_back() {
    let dir = tempfile::tempdir().unwrap();
    let spec = spec(dir.path());
    let run = |lead: bool| {
        let tuning = JointTuning::default().with(|t| {
            t.pm.types = vec!["ETCH".into()];
            t.pm.factors = vec![2.0];
            t.pm.seeds = 3;
            t.release.seeds = 3;
            t.release.tolerance = 0.2;
            t.confirm_seeds = 3;
            t.rounds = 1;
            (t.worths, t.worths_lead) = (vec![0.1, 1000.0], lead);
        });
        tune_joint(&spec, &opts(), &tuning, &mut |_| {}).unwrap()
    };
    let (cycle, lead) = (run(false), run(true));
    let (c, l) = (&cycle.worths[1], &lead.worths[1]);
    // by cycle time a tight limit, whose lots wait before the line
    assert!(c.gain.cycle_time_h > l.gain.cycle_time_h);
    assert!(c.gain.lead_time_h.unwrap() < 0.0, "{:?}", c.gain);
    // by lead time none that makes the delivery later
    assert!(l.gain.lead_time_h.unwrap() > 0.0, "{:?}", l.gain);
    for p in &lead.worths {
        for (g, v) in [(&p.gain, p.value), (p.confirmed.as_ref().unwrap(), p.confirmed_value)] {
            let of = g.shipped + p.worth * g.lead_time_h.unwrap();
            assert!((v.unwrap().0 - of).abs() < 1e-6 * p.worth.max(1.0));
            if let Some(x) = g.level {
                assert!((x + g.more_shipped / g.more_lead_h.unwrap()).abs() < 1e-9 * x.max(1.0));
            }
        }
    }
    // the objective of the PM search alone
    let objective: Objective = "worth-lead:3".parse().unwrap();
    assert_eq!(objective, Objective::WorthLead(3.0));
    assert!("worth-lead:0".parse::<Objective>().unwrap_err().contains("positive number"));
    assert!("worth-leads:1".parse::<Objective>().is_err());
    let mut o = opts();
    o.conwip = Some(12);
    let by = |objective| {
        let t = wafertwin_cli::PmTuning::default().with(|t| {
            (t.types, t.factors, t.seeds, t.objective) = (vec!["ETCH".into()], vec![0.5, 2.0], 3, objective);
            t.max_loss = 0.9;
        });
        tune_pm(&spec, &o, &t, &mut |_| {}).unwrap()
    };
    let value = |t: &wafertwin_cli::PmTrial| {
        t.runs.iter().map(|r| r.shipped as f64 - 3.0 * r.lead_time_h.unwrap()).sum::<f64>() / 3.0
    };
    let found = by(objective);
    assert!(found.trials.iter().all(|t| value(t) <= value(&found.best) + 1e-9));
}
