//! `break_even`: the repair time from which a type's PMs pay.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use wafertwin_cli::{BreakEvenAt, BreakEvenOptions, Objective, Options, Verdict, break_even, equipment_from_json};

/// The mini fab with ETCH wearing out (Weibull 4, 60 h, repaired in
/// `mttr_h`) and renewed by a 2 h PM every 40 h, CMP failing at random with
/// a PM that restores nothing.
fn spec(dir: &Path, mttr_h: f64) -> PathBuf {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/minifab/fabspec.json");
    let mut spec: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    for eq in spec["equipment"].as_array_mut().unwrap() {
        match eq["id"].as_str().unwrap() {
            "ETCH" => {
                eq["mtbf_h"] = json!(60.0);
                eq["mttr_h"] = json!(mttr_h);
                eq["failure_dist"] = json!("weibull");
                eq["weibull_shape"] = json!(4.0);
                eq["pm"] = json!([{"name": "clean", "every_h": 40.0, "duration_h": 2.0, "as_good_as_new": true}]);
            }
            "CMP" => {
                eq["failure_dist"] = json!("exponential");
                eq["pm"] = json!([{"name": "pad", "every_h": 24.0, "duration_h": 1.0}]);
            }
            _ => {}
        }
    }
    let out = dir.join(format!("fabspec-{mttr_h}.json"));
    std::fs::write(&out, spec.to_string()).unwrap();
    out
}

fn opts() -> Options {
    let mut v = Options::default();
    v.horizon_h = 24.0 * 60.0;
    v
}

#[test]
fn the_pms_pay_from_the_same_repair_time_wherever_the_search_starts() {
    let dir = tempfile::tempdir().unwrap();
    let options = BreakEvenOptions::default();
    let mut seen = 0;
    let found = break_even(&spec(dir.path(), 0.5), &opts(), &options, &mut |_, _| seen += 1).unwrap();
    // CMP's PM restores nothing: named first, not simulated
    assert_eq!((found[0].types[0].as_str(), found[0].at), ("CMP", BreakEvenAt::Never));
    assert!(found[0].trials.is_empty() && found[0].as_given().is_none());
    let etch = &found[1];
    assert_eq!((etch.types.as_slice(), etch.mttr_h.as_slice()), (&["ETCH".to_string()][..], &[0.5][..]));
    assert_eq!(seen, etch.trials.len());
    let BreakEvenAt::Factor(f) = etch.at else { panic!("{:?}", etch.at) };
    // all three tools stop for their PMs at once, which costs more than the
    // hours: past the ~3.7 h at which the downtime is level
    let hours = 0.5 * f;
    assert!((3.7..9.0).contains(&hours), "{hours}");
    // the seeds agree on both sides of it
    let (from, to) = etch.clear_between();
    assert!(from.unwrap() < f && f < to.unwrap(), "{from:?} {f} {to:?}");
    assert_eq!(etch.as_given().unwrap().fewer_pays(), Some(true));
    // one tool at a time the others take the lots, while a failure still
    // stops the lot in process: the PMs pay much earlier
    let mut apart = opts();
    apart.pm_stagger = true;
    let only = options.clone().with(|o| o.types = vec!["ETCH".into()]);
    let staggered = break_even(&spec(dir.path(), 0.5), &apart, &only, &mut |_, _| {}).unwrap();
    let BreakEvenAt::Factor(a) = staggered[0].at else { panic!("{:?}", staggered[0].at) };
    assert!(a < 0.5 * f, "{a} {f}");
    // repairs already long: the search goes down to about the same hours
    let down = break_even(&spec(dir.path(), 12.0), &opts(), &only, &mut |_, _| {}).unwrap();
    assert_eq!(down[0].as_given().unwrap().fewer_pays(), Some(false));
    let BreakEvenAt::Factor(g) = down[0].at else { panic!("{:?}", down[0].at) };
    assert!((12.0 * g / hours - 1.0).abs() < 0.25, "{hours} {}", 12.0 * g);
}

#[test]
fn the_search_goes_on_until_the_seeds_settle_both_sides() {
    let dir = tempfile::tempdir().unwrap();
    // a tolerance met at once, and few seeds: only the steps outwards settle it
    let options = BreakEvenOptions::default().with(|o| {
        o.types = vec!["ETCH".into()];
        o.seeds = 3;
        o.tolerance = 1.0;
    });
    let mut order = Vec::new();
    let mut run = opts();
    run.horizon_h = 24.0 * 30.0;
    let found = break_even(&spec(dir.path(), 0.5), &run, &options, &mut |_, t| order.push(t.clone())).unwrap();
    let b = &found[0];
    let BreakEvenAt::Factor(f) = b.at else { panic!("{:?}", b.at) };
    let turn = order.iter().position(|t| t.gain.unwrap() < 0.0).unwrap();
    assert!(order[turn - 1].factor < f && f < order[turn].factor);
    // not settled at the turn, so it went on, just until it was
    assert_eq!(order[turn].fewer_pays(), None);
    assert!(order.len() > turn + 1);
    let settled = order.iter().position(|t| t.fewer_pays() == Some(false)).unwrap();
    assert_eq!((settled, b.clear_between().1), (order.len() - 1, Some(order[settled].factor)));
}

#[test]
fn the_comparison_as_given_is_the_line_with_and_without_the_pms() {
    let dir = tempfile::tempdir().unwrap();
    let path = spec(dir.path(), 0.5);
    let options = BreakEvenOptions::default().with(|o| {
        o.types = vec!["ETCH".into()];
        o.seeds = 2;
        o.max_factor = 2.0;
        o.objective = Objective::CycleTime;
    });
    let found = break_even(&path, &opts(), &options, &mut |_, _| {}).unwrap();
    // two short steps up: still no break-even
    assert_eq!(found[0].at, BreakEvenAt::Above(2.0));
    assert_eq!(found[0].trials.iter().map(|t| t.factor).collect::<Vec<_>>(), [1.0, 2.0]);
    let costs = wafertwin_cli::downtime_costs(
        &path,
        &opts(),
        &wafertwin_cli::DowntimeOptions::default().with(|o| {
            o.types = vec!["ETCH".into()];
            o.causes = vec![wafertwin_cli::Cause::Pm];
            o.seeds = 2;
        }),
        &mut |_| {},
    )
    .unwrap();
    let now = found[0].as_given().unwrap();
    assert_eq!((&now.given, &now.fewer), (&costs.baseline, &costs.costs[0].runs));
    assert_eq!((now.gain, now.shipped), (costs.costs[0].cycle_time_h, costs.costs[0].shipped));
    // at the doubled repair: the spec with that repair
    let twice =
        break_even(&spec(dir.path(), 1.0), &opts(), &options.clone().with(|o| o.max_factor = 1.0), &mut |_, _| {})
            .unwrap();
    assert_eq!(twice[0].trials[0].given, found[0].trials[1].given);
    assert_eq!(twice[0].trials[0].fewer, found[0].trials[1].fewer);
}

#[test]
fn major_failures_count_in_the_mean_repair_time() {
    let dir = tempfile::tempdir().unwrap();
    let path = spec(dir.path(), 0.5);
    let mut spec: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    for eq in spec["equipment"].as_array_mut().unwrap() {
        if eq["id"] == "ETCH" {
            eq["major_failure"] = json!({"probability": 0.1, "mttr_h": 40.0});
        }
    }
    let major = dir.path().join("major.json");
    std::fs::write(&major, spec.to_string()).unwrap();
    let options = BreakEvenOptions::default().with(|o| {
        o.types = vec!["ETCH".into()];
        o.max_factor = 2.0;
        o.min_factor = 0.5;
    });
    let found = &break_even(&major, &opts(), &options, &mut |_, _| {}).unwrap()[0];
    assert!((found.mttr_h[0] - (0.9 * 0.5 + 0.1 * 40.0)).abs() < 1e-12);
    // twice the repairs: both kinds of them
    for eq in spec["equipment"].as_array_mut().unwrap() {
        if eq["id"] == "ETCH" {
            eq["mttr_h"] = json!(1.0);
            eq["major_failure"]["mttr_h"] = json!(80.0);
        }
    }
    std::fs::write(&major, spec.to_string()).unwrap();
    let twice = &break_even(&major, &opts(), &options, &mut |_, _| {}).unwrap()[0];
    let at = |b: &wafertwin_cli::BreakEven, f: f64| b.trials.iter().find(|t| t.factor == f).cloned();
    let (a, b) = (at(found, 2.0), at(twice, 1.0));
    let (c, d) = (at(found, 1.0), at(twice, 0.5));
    // whichever way the searches went, they met at one of the two
    assert!(
        a.is_some() && a.as_ref().map(|t| &t.fewer) == b.as_ref().map(|t| &t.fewer)
            || c.is_some() && c.as_ref().map(|t| &t.fewer) == d.as_ref().map(|t| &t.fewer)
    );
}

#[test]
fn what_cannot_be_compared_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let path = spec(dir.path(), 0.5);
    let error = |f: &dyn Fn(&mut BreakEvenOptions)| {
        let options = BreakEvenOptions::default().with(|o| f(o));
        break_even(&path, &opts(), &options, &mut |_, _| {}).unwrap_err().to_string()
    };
    assert!(error(&|o| o.types = vec!["NOPE".into()]).contains("NOPE"));
    assert!(error(&|o| o.types = vec!["WET".into()]).contains("no PMs"));
    assert!(error(&|o| o.pm_factor = 0.5).contains("PM factor"));
    assert!(error(&|o| o.objective = Objective::ShippedFirst).contains("shipped-first"));
    assert!(error(&|o| o.seeds = 0).contains("seed"));
    assert!(error(&|o| o.max_factor = 0.5).contains("repair factors"));
    let mut quiet = opts();
    quiet.failures = false;
    assert!(break_even(&path, &quiet, &BreakEvenOptions::default(), &mut |_, _| {}).is_err());
    // together: one search over both types, CMP's idle PM included
    let both = BreakEvenOptions::default().with(|o| {
        o.together = true;
        o.seeds = 1;
        o.max_factor = 1.0;
    });
    let found = break_even(&path, &opts(), &both, &mut |_, _| {}).unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!((found[0].types.len(), found[0].mttr_h.as_slice()), (2, &[4.0, 0.5][..]));
}

#[test]
fn a_case_is_compared_at_its_own_repairs_and_decides_the_verdict() {
    let dir = tempfile::tempdir().unwrap();
    let path = spec(dir.path(), 0.5);
    let etch = |mttr_h: f64| {
        let all: Value = serde_json::from_str(&std::fs::read_to_string(spec(dir.path(), mttr_h)).unwrap()).unwrap();
        let eq = all["equipment"].as_array().unwrap().iter().find(|e| e["id"] == "ETCH").unwrap().clone();
        equipment_from_json(&json!({"ETCH": eq}).to_string()).unwrap()
    };
    let only = BreakEvenOptions::default().with(|o| o.types = vec!["ETCH".into()]);
    let with = |cases: Vec<(&str, f64)>| {
        only.clone().with(|o| o.cases = cases.iter().map(|(n, h)| ((*n).to_string(), etch(*h))).collect())
    };
    let mut named = Vec::new();
    let found =
        break_even(&path, &opts(), &with(vec![("short", 0.4), ("long", 24.0)]), &mut |_, t| named.push(t.case.clone()))
            .unwrap();
    let b = &found[0];
    // repairs of 0.5 h and 24 h lie on both sides of the break-even
    assert_eq!(b.verdict(), Some(Verdict::Depends));
    assert_eq!(b.cases.iter().map(|c| c.fewer_pays()).collect::<Vec<_>>(), [Some(true), Some(false)]);
    assert_eq!(named[named.len() - 2..], [Some("short".to_string()), Some("long".to_string())]);
    // a case is the line with that equipment; the search is as without cases
    let mut long = opts();
    long.equipment = etch(24.0);
    let alone = break_even(&path, &long, &only, &mut |_, _| {}).unwrap();
    let now = alone[0].as_given().unwrap();
    assert_eq!((&now.given, &now.fewer), (&b.cases[1].given, &b.cases[1].fewer));
    let plain = break_even(&path, &opts(), &only, &mut |_, _| {}).unwrap();
    assert_eq!((plain[0].at, &plain[0].trials, plain[0].verdict()), (b.at, &b.trials, None));
    // repairs alike short leave the answer as it is
    let near = break_even(&path, &opts(), &with(vec![("short", 0.4), ("longer", 0.7)]), &mut |_, _| {}).unwrap();
    assert_eq!(near[0].verdict(), Some(Verdict::Holds(true)));

    let fails = |o: BreakEvenOptions| break_even(&path, &opts(), &o, &mut |_, _| {}).unwrap_err().to_string();
    assert!(fails(with(vec![("a", 1.0), ("a", 2.0)])).contains("taken"));
    assert!(fails(with(vec![("a", 1.0)]).with(|o| o.seeds = 1)).contains("two seeds"));
    let mut bad = etch(1.0);
    bad.get_mut("ETCH").unwrap().mttr_h = Some(-1.0);
    assert!(fails(only.clone().with(|o| o.cases = vec![("a".into(), bad)])).contains("ETCH"));
}
