//! `load_curve`: lines compared at the same release plans.

use std::path::{Path, PathBuf};

use wafertwin_cli::{KeepUp, LoadCurve, Options, keep_up, load_curve, parse_combo};

fn spec() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/minifab/fabspec.json")
}

fn opts() -> Options {
    let mut v = Options::default();
    v.horizon_h = 24.0 * 30.0;
    v
}

#[test]
fn lines_are_paired_with_the_one_as_given_at_every_factor() {
    let curve = LoadCurve::default().with(|c| {
        c.factors = vec![0.8, 1.6];
        c.seeds = 3;
        c.lines = vec![
            ("implant".into(), parse_combo("IMPLANT=tool").unwrap()),
            ("two".into(), parse_combo("IMPLANT=tool+LITHO=tool").unwrap()),
        ];
    });
    let mut seen = Vec::new();
    let r = load_curve(&spec(), &opts(), &curve, &mut |l| seen.push(l.name.clone())).unwrap();
    assert_eq!(seen, ["as given", "implant", "two"]);
    assert_eq!(r.from_h, 360.0);
    let given = &r.lines[0];
    for line in &r.lines {
        assert_eq!(line.points.iter().map(|p| p.trial.factor).collect::<Vec<_>>(), [0.8, 1.6]);
        for (p, g) in line.points.iter().zip(&given.points) {
            assert_eq!(p.trial.runs.iter().map(|r| r.seed).collect::<Vec<_>>(), [0, 1, 2]);
            // the same plan is released to every line
            assert_eq!(p.trial.released(), g.trial.released());
            if line.name == "as given" {
                assert!(p.added_shipped.is_none() && p.saved_cycle_time_h.is_none() && p.saved_wip.is_none());
            } else {
                let (d, hw) = p.added_shipped.unwrap();
                assert!((d - (p.trial.shipped() - g.trial.shipped())).abs() < 1e-9 && hw.is_some());
                let (d, _) = p.saved_cycle_time_h.unwrap();
                let want = g.trial.cycle_time_h().unwrap() - p.trial.cycle_time_h().unwrap();
                assert!((d - want).abs() < 1e-9);
            }
        }
    }
    // overloaded, the bottleneck's tool ships more; at 0.8 there is nothing more to ship
    let added = |k: usize| r.lines[1].points[k].added_shipped.unwrap().0;
    assert!(added(1) > 20.0 && added(1) > 5.0 * added(0).abs(), "{} {}", added(0), added(1));
}

#[test]
fn a_line_shows_its_failures_and_the_hours_its_tools_stand() {
    let curve = LoadCurve::default().with(|c| {
        c.factors = vec![0.8];
        c.seeds = 3;
        c.from_h = Some(0.0);
        c.lines = vec![("quick".into(), parse_combo("LITHO=repairs:0.5").unwrap())];
    });
    let r = load_curve(&spec(), &opts(), &curve, &mut |_| {}).unwrap();
    let (given, quick) = (&r.lines[0].points[0], &r.lines[1].points[0]);
    assert!(given.added_failures.is_none() && given.saved_pm_h.is_none() && given.saved_down_h.is_none());
    // the spec has no PMs; its repairs show
    assert!(given.trial.failures() > 0.0 && given.trial.down_h() > 0.0);
    assert_eq!(given.trial.pm_h(), 0.0);
    let (saved, _) = quick.saved_down_h.unwrap();
    assert!(saved > 0.0 && (saved - (given.trial.down_h() - quick.trial.down_h())).abs() < 1e-9);
    let (added, _) = quick.added_failures.unwrap();
    assert!((added - (quick.trial.failures() - given.trial.failures())).abs() < 1e-9);
    // the KPIs of the same run count the same failures and hours not up
    let mut o = opts();
    o.release_factor = 0.8;
    let out = std::env::temp_dir().join(format!("wt-load-curve-{}", std::process::id()));
    let k = wafertwin_cli::run_example(&spec(), &out, &o).unwrap().kpis;
    let run = &given.trial.runs[0];
    assert_eq!(k.groups.iter().map(|g| g.failures).sum::<usize>(), run.failures);
    let not_up: f64 = k.groups.iter().map(|g| (1.0 - g.availability) * g.tools as f64 * o.horizon_h).sum();
    // the KPI is rounded to three decimals
    let tools: usize = k.groups.iter().map(|g| g.tools).sum();
    assert!((not_up - run.down_h).abs() <= 0.0005 * tools as f64 * o.horizon_h, "{not_up} {}", run.down_h);
    std::fs::remove_dir_all(&out).ok();
}

#[test]
fn a_point_is_the_keep_up_trial_of_its_factor() {
    let curve = LoadCurve::default().with(|c| {
        c.factors = vec![1.0];
        c.base = parse_combo("FURNACE=tool").unwrap();
    });
    let r = load_curve(&spec(), &opts(), &curve, &mut |_| {}).unwrap();
    let search = KeepUp::default().with(|k| k.base = parse_combo("FURNACE=tool").unwrap());
    let k = keep_up(&spec(), &opts(), &search, &mut |_| {}).unwrap();
    assert_eq!(r.lines[0].points[0].trial, k.trials[0]);
}

#[test]
fn bad_curves_are_refused() {
    let tool = || parse_combo("FURNACE=tool").unwrap();
    let c = LoadCurve::default;
    for (bad, msg) in [
        (c().with(|c| c.seeds = 0), "seed"),
        (c().with(|c| c.factors = vec![]), "positive"),
        (c().with(|c| c.factors = vec![1.0, -1.0]), "positive"),
        (c().with(|c| c.from_h = Some(1e9)), "before the horizon"),
        (c().with(|c| c.lines = vec![("a".into(), tool()), ("a".into(), tool())]), "taken"),
        (c().with(|c| c.lines = vec![("a".into(), vec![])]), "no lever"),
        (c().with(|c| c.lines = vec![("a".into(), parse_combo("NOPE=tool").unwrap())]), "NOPE"),
    ] {
        let e = load_curve(&spec(), &opts(), &bad, &mut |_| {}).unwrap_err().to_string();
        assert!(e.contains(msg), "{e}");
    }
}
