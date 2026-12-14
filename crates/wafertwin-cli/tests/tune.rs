//! `tune_release`: the tightest release-control limit that ships enough.

use std::path::{Path, PathBuf};

use wafertwin_cli::{Control, Options, Trial, Tuning, run_example, tune_release, tune_release_with};

fn spec() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/minifab/fabspec.json")
}

fn opts() -> Options {
    {
        let mut v = Options::default();
        v.horizon_h = 24.0 * 30.0;
        v
    }
}

fn check(control: Control) -> Vec<Trial> {
    let mut seen = Vec::new();
    let tuned = tune_release(&spec(), &opts(), control, 0.01, 0.05, &mut |t| seen.push(t.clone())).unwrap();
    assert_eq!(seen, tuned.trials);
    let none = &tuned.trials[0];
    assert_eq!(none.limit, None);
    assert!(none.feasible);
    let tightest = tuned.tightest.clone().expect("a limit that ships enough");
    assert!(tightest.feasible);
    assert!(tightest.shipped as f64 >= 0.99 * none.shipped as f64);
    // the limit just below it ships too few
    let below = tuned.trials.iter().filter(|t| t.limit < tightest.limit && t.limit.is_some());
    let below = below.max_by(|a, b| a.limit.unwrap().total_cmp(&b.limit.unwrap())).expect("a tighter trial");
    assert!(!below.feasible);
    match control {
        Control::Conwip => assert_eq!(below.limit.unwrap() + 1.0, tightest.limit.unwrap()),
        Control::Workload => assert!(tightest.limit.unwrap() / below.limit.unwrap() <= 1.05),
    }
    // the best lead time is one that ships enough
    assert!(tuned.best.feasible);
    assert!(tuned.trials.iter().filter(|t| t.feasible).all(|t| t.lead_time_h >= tuned.best.lead_time_h));
    tuned.trials
}

#[test]
fn the_workload_limit_is_bracketed_and_bisected() {
    let trials = check(Control::Workload);
    // on the mini fab a workload limit cuts the cycle time
    assert!(trials.iter().any(|t| t.feasible && t.cycle_time_h < trials[0].cycle_time_h));
}

#[test]
fn the_conwip_limit_is_found_to_one_lot() {
    let trials = check(Control::Conwip);
    assert!(trials.iter().all(|t| t.limit.is_none_or(|l| l.fract() == 0.0)));
}

#[test]
fn a_trial_is_the_run_with_that_limit() {
    let mut first = None;
    tune_release(&spec(), &opts(), Control::Conwip, 0.01, 0.05, &mut |t| {
        if t.limit.is_some() && first.is_none() {
            first = Some(t.clone());
        }
    })
    .unwrap();
    let first = first.unwrap();
    let dir = tempfile::tempdir().unwrap();
    let o = {
        let mut v = opts();
        v.conwip = Some(first.limit.unwrap() as u32);
        v
    };
    let k = run_example(&spec(), dir.path(), &o).unwrap().kpis;
    // the full run adds the sensor alarms, which do not move lots
    assert_eq!(k.lots_shipped, first.shipped);
    assert_eq!(k.mean_cycle_time_h, first.cycle_time_h);
    assert_eq!(k.release_hold.unwrap().mean_lead_time_h, first.lead_time_h);
}

#[test]
fn a_bad_loss_is_refused() {
    for loss in [-0.1, 1.0] {
        assert!(tune_release(&spec(), &opts(), Control::Workload, loss, 0.05, &mut |_| {}).is_err());
    }
}

#[test]
fn several_seeds_give_means_and_intervals() {
    let tuning = Tuning::default().with(|t| t.seeds = 3);
    let tuned = tune_release_with(&spec(), &opts(), &tuning, &mut |_| {}).unwrap();
    let one = tune_release(&spec(), &opts(), Control::Workload, 0.01, 0.05, &mut |_| {}).unwrap();
    for t in &tuned.trials {
        assert_eq!(t.runs.iter().map(|r| r.seed).collect::<Vec<_>>(), [0, 1, 2]);
        let mean = t.runs.iter().map(|r| r.shipped as f64).sum::<f64>() / 3.0;
        assert_eq!(t.shipped, mean.round() as usize);
        let ct = t.runs.iter().map(|r| r.cycle_time_h.unwrap()).sum::<f64>() / 3.0;
        assert!((t.cycle_time_h.unwrap() - ct).abs() < 1e-9);
        assert!(t.ci95(|r| r.cycle_time_h).is_some_and(|c| c >= 0.0));
        // seed 0's run is the single-seed search's run at the same limit
        if let Some(s) = one.trials.iter().find(|s| s.limit == t.limit) {
            assert_eq!(s.runs, t.runs[..1]);
        }
    }
    assert!(one.trials.iter().all(|t| t.runs.len() == 1 && t.ci95(|r| r.cycle_time_h).is_none()));
    // the seeds run in parallel, the result does not depend on it
    assert_eq!(tune_release_with(&spec(), &opts(), &tuning, &mut |_| {}).unwrap(), tuned);
    assert!(tune_release_with(&spec(), &opts(), &Tuning::default().with(|t| t.seeds = 0), &mut |_| {}).is_err());
}
