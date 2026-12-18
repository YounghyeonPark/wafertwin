//! `tune_pm`: PM intervals searched by simulation.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use wafertwin_cli::{Options, PmTrial, PmTuning, scale_pm, tune_pm};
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
