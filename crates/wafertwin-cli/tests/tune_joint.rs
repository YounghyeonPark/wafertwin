//! `tune_joint`: PM intervals and the release-control limit in turn, and
//! equipment types given to a run.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use wafertwin_cli::{
    JointTrial, JointTuning, Options, equipment_from_json, run_example, scale_pm, tune_joint, tune_pm,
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
