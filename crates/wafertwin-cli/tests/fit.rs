//! `fit_events` (`wafertwin fit`): failure models and PM plans from a run's
//! event file, JSONL and Parquet alike.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use wafertwin_analytics::PmAdvice;
use wafertwin_cli::{FitRun, Format, Options, fit_events, read_event_file, run_example};

/// The mini fab with ETCH failing by wear-out (Weibull 3) and a 1 h PM every
/// 48 h that restores half its age.
fn spec(dir: &Path) -> PathBuf {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/minifab/fabspec.json");
    let mut spec: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    for eq in spec["equipment"].as_array_mut().unwrap() {
        if eq["id"] == "ETCH" {
            eq["mtbf_h"] = json!(40.0);
            eq["failure_dist"] = json!("weibull");
            eq["weibull_shape"] = json!(3.0);
            eq["pm"] = json!([{"name": "clean", "every_h": 48.0, "duration_h": 1.0, "restoration": 0.5}]);
        }
    }
    let out = dir.join("fabspec.json");
    std::fs::write(&out, spec.to_string()).unwrap();
    out
}

#[test]
fn a_runs_events_give_the_same_fits_from_jsonl_and_parquet() {
    let dir = tempfile::tempdir().unwrap();
    let spec = spec(dir.path());
    let mut fitted = Vec::new();
    for (name, format) in [("text", Format::Text), ("parquet", Format::Parquet)] {
        let out = dir.path().join(name);
        let opts = {
            let mut v = Options::default();
            v.horizon_h = 24.0 * 120.0;
            v.format = format;
            v.scene_hours = Some(1.0);
            v
        };
        run_example(&spec, &out, &opts).unwrap();
        // the folder finds its events file
        let events = read_event_file(&out).unwrap();
        fitted.push(fit_events(&events, None, &FitRun::default()).unwrap());
    }
    assert_eq!(fitted[0], fitted[1]);
    let f = &fitted[0];
    assert!((f.span_h - 24.0 * 120.0).abs() < 1.0, "{}", f.span_h);
    let etch = f.keys.iter().find(|k| k.fit.key == "ETCH").unwrap();
    let (shape, r) = (etch.fit.shape_ci95.unwrap(), etch.fit.restoration_ci95.unwrap());
    assert!(shape[0] <= 3.0 && 3.0 <= shape[1], "{etch:?}");
    assert!(r[0] <= 0.5 && 0.5 <= r[1], "{etch:?}");
    assert!(etch.fit.ageing_p.unwrap() < 0.05, "{etch:?}");
    assert_eq!(etch.down.pm_h, Some(1.0));
    // the PM plan runs on the times seen
    let plan = etch.plan.as_ref().unwrap();
    assert!(matches!(plan.advice, PmAdvice::Pm | PmAdvice::NoGain), "{plan:?}");
    // groups without PMs get no plan unless a PM's hours are given
    let litho = f.keys.iter().find(|k| k.fit.key == "LITHO").unwrap();
    assert!(litho.down.pms == 0 && litho.plan.is_none());
}

#[test]
fn given_hours_plan_every_group_and_no_plan_plans_none() {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("out");
    let opts = {
        let mut v = Options::default();
        v.horizon_h = 24.0 * 30.0;
        v.scene_hours = Some(1.0);
        v
    };
    run_example(&spec(dir.path()), &out, &opts).unwrap();
    let events = read_event_file(&out.join("events.jsonl")).unwrap();
    let given = FitRun::default().with(|r| {
        r.mttr_h = Some(4.0);
        r.pm_h = Some(1.0);
        r.cycles = 500;
    });
    let f = fit_events(&events, None, &given).unwrap();
    assert!(f.keys.iter().all(|k| k.plan.is_some()));
    let none = fit_events(&events, None, &FitRun::default().with(|r| r.plan = false)).unwrap();
    assert!(none.keys.iter().all(|k| k.plan.is_none()));
    assert_eq!(f.keys.iter().map(|k| &k.fit).collect::<Vec<_>>(), none.keys.iter().map(|k| &k.fit).collect::<Vec<_>>());
    // chosen per key: every key compares the four readings and plans with its clock
    let chosen = fit_events(&events, None, &FitRun::default().with(|r| r.select = true)).unwrap();
    for k in &chosen.keys {
        let c = k.chosen.as_ref().unwrap();
        assert_eq!((k.candidates.len(), k.pm_clock), (4, c.pm_clock), "{k:?}");
    }
    assert!(f.keys.iter().all(|k| k.chosen.is_none() && k.candidates.is_empty()));
    // a known restoration for one key: only its two clocks at it
    let key = chosen.keys[0].fit.key.clone();
    let known = FitRun::default().with(|r| {
        r.select = true;
        r.fit.restorations.insert(key.clone(), 0.25);
    });
    let k = fit_events(&events, None, &known).unwrap();
    for (a, b) in k.keys.iter().zip(&chosen.keys) {
        if a.fit.key == key {
            assert!(a.candidates.iter().all(|c| c.fixed_restoration == Some(0.25)), "{a:?}");
            assert_eq!(a.candidates.len(), 2);
        } else {
            assert_eq!(a, b);
        }
    }
    // plans: the known restoration, unless one is planned for the key
    let planned = |f: &dyn Fn(&mut FitRun)| {
        let run = FitRun::default().with(|r| {
            r.mttr_h = Some(4.0);
            r.pm_h = Some(1.0);
            r.cycles = 200;
            r.fit.restorations.insert(key.clone(), 0.25);
            f(r);
        });
        fit_events(&events, None, &run)
    };
    let restoration_of = |f: &wafertwin_cli::Fitted, k: &str| {
        f.keys.iter().find(|x| x.fit.key == k).unwrap().plan.as_ref().unwrap().restoration
    };
    let other = chosen.keys[1].fit.key.clone();
    let p = planned(&|_| {}).unwrap();
    assert_eq!(restoration_of(&p, &key), 0.25);
    let p = planned(&|r| r.plan_restoration = Some(0.5)).unwrap();
    assert_eq!((restoration_of(&p, &key), restoration_of(&p, &other)), (0.5, 0.5));
    let p = planned(&|r| {
        r.plan_restoration = Some(0.5);
        r.plan_restorations.insert(key.clone(), 0.75);
    })
    .unwrap();
    assert_eq!((restoration_of(&p, &key), restoration_of(&p, &other)), (0.75, 0.5));
    let err = planned(&|r| _ = r.plan_restorations.insert("nowhere".into(), 0.5)).unwrap_err();
    assert!(err.to_string().contains("nowhere"), "{err}");
}
