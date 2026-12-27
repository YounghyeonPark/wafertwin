//! `keep_up`: the largest factor on the release plan the line keeps up with.

use std::path::{Path, PathBuf};

use wafertwin_cli::{KeepUp, Options, keep_up, parse_combo};

fn spec() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/minifab/fabspec.json")
}

fn opts() -> Options {
    let mut v = Options::default();
    v.horizon_h = 24.0 * 30.0;
    v
}

#[test]
fn the_search_brackets_the_plan_the_line_keeps_up_with() {
    let search = KeepUp::default().with(|k| {
        k.seeds = 2;
        k.max_factor = 2.0;
        k.step = 0.25;
        k.tolerance = 0.05;
    });
    let mut seen = 0;
    let k = keep_up(&spec(), &opts(), &search, &mut |_| seen += 1).unwrap();
    assert_eq!(seen, k.trials.len());
    assert_eq!(k.from_h, 0.5 * 24.0 * 30.0);
    // planned at 85 % utilization: the plan itself is kept up with, twice it not
    let f = k.factor.expect("a factor keeps up");
    assert!((1.0..2.0).contains(&f), "{f}");
    let best = k.best().unwrap();
    assert!(best.keeps_up && best.ratio >= 1.0 - search.slack);
    // the factor just above it (within the tolerance) does not keep up
    let above = k.trials.iter().filter(|t| t.factor > f).map(|t| t.factor).fold(f64::INFINITY, f64::min);
    assert!(above - f <= search.tolerance + 1e-12, "{f} {above}");
    assert!(!k.trials.iter().find(|t| t.factor == above).unwrap().keeps_up);
    for t in &k.trials {
        assert_eq!(t.runs.len(), 2);
        assert_eq!(t.keeps_up, t.ratio >= 1.0 - search.slack);
        // the window's WIP growth is what it released minus what it shipped
        for r in &t.runs {
            assert_eq!(r.wip_end - r.wip_from, r.released as i64 - r.shipped as i64);
        }
    }
    // more releases, more WIP growth
    let mut by_factor: Vec<_> = k.trials.iter().collect();
    by_factor.sort_by(|a, b| a.factor.total_cmp(&b.factor));
    assert!(by_factor.first().unwrap().released() < by_factor.last().unwrap().released());
}

#[test]
fn a_plan_kept_up_with_stops_at_once_and_bad_searches_are_refused() {
    let one = KeepUp::default().with(|k| k.seeds = 1);
    let k = keep_up(&spec(), &opts(), &one, &mut |_| {}).unwrap();
    assert_eq!((k.factor, k.trials.len()), (Some(1.0), 1));
    // the same with a base: the base's line is the one searched
    let based = one.clone().with(|k| k.base = parse_combo("FURNACE=tool").unwrap());
    assert_eq!(keep_up(&spec(), &opts(), &based, &mut |_| {}).unwrap().factor, Some(1.0));
    for (bad, msg) in [
        (one.clone().with(|k| k.seeds = 0), "seed"),
        (one.clone().with(|k| k.confirm_seeds = 1), "at least 2"),
        (one.clone().with(|k| k.step = 0.0), "positive"),
        (one.clone().with(|k| k.slack = 1.0), "slack"),
        (one.clone().with(|k| k.from_h = Some(1e9)), "before the horizon"),
        (one.clone().with(|k| k.base = parse_combo("NOPE=tool").unwrap()), "NOPE"),
    ] {
        let e = keep_up(&spec(), &opts(), &bad, &mut |_| {}).unwrap_err().to_string();
        assert!(e.contains(msg), "{e}");
    }
}

#[test]
fn an_unclear_factor_gets_more_seeds() {
    let search = KeepUp::default().with(|k| {
        k.seeds = 2;
        k.max_factor = 2.0;
        k.step = 0.25;
        k.tolerance = 0.05;
    });
    let fixed = keep_up(&spec(), &opts(), &search, &mut |_| {}).unwrap();
    assert!(fixed.trials.iter().any(|t| !t.clear), "the case must have an unclear factor");
    let k = keep_up(&spec(), &opts(), &search.clone().with(|k| k.max_seeds = 5), &mut |_| {}).unwrap();
    for t in &k.trials {
        // 2, 4, then the one left
        assert!(matches!(t.runs.len(), 2 | 4 | 5), "{}", t.runs.len());
        assert!(t.clear || t.runs.len() == 5);
        assert!(t.runs.iter().enumerate().all(|(i, r)| r.seed == i as u64));
        // the first seeds are those of the fixed search; clear ones stay as they were
        if let Some(f) = fixed.trials.iter().find(|f| f.factor == t.factor) {
            assert_eq!(f.runs[..], t.runs[..2]);
            assert_eq!(f.clear, t.runs.len() == 2);
        }
    }
    // twice the plan is out of reach whatever the seeds
    assert!(k.clearly_over().is_some_and(|f| f <= 2.0));
    if let (Some(kept), Some(over)) = (k.clearly_kept(), k.clearly_over()) {
        assert!(kept < over);
    }
}

#[test]
fn the_factors_found_run_again_on_later_seeds() {
    let search = KeepUp::default().with(|k| {
        k.seeds = 2;
        k.max_seeds = 5;
        k.max_factor = 2.0;
        k.step = 0.25;
        k.tolerance = 0.05;
    });
    let plain = keep_up(&spec(), &opts(), &search, &mut |_| {}).unwrap();
    assert!(plain.confirmed.is_empty() && plain.confirmed_kept().is_none());
    let mut seen = 0;
    let k = keep_up(&spec(), &opts(), &search.clone().with(|k| k.confirm_seeds = 6), &mut |_| seen += 1).unwrap();
    // the search itself is unchanged
    assert_eq!((&k.trials, k.factor, seen), (&plain.trials, plain.factor, plain.trials.len()));
    let mut want: Vec<f64> = k.factor.into_iter().chain(k.clearly_kept()).collect();
    want.sort_by(|a, b| b.total_cmp(a));
    want.dedup();
    assert_eq!(k.confirmed.iter().map(|t| t.factor).collect::<Vec<_>>(), want);
    for t in &k.confirmed {
        // seeds 0 to 4 belong to the search
        assert_eq!(t.runs.iter().map(|r| r.seed).collect::<Vec<_>>(), [5, 6, 7, 8, 9, 10]);
    }
    let kept = k.confirmed.iter().find(|t| t.clear && t.keeps_up).map(|t| t.factor);
    assert_eq!(k.confirmed_kept(), kept);
}

#[test]
fn the_release_factor_loads_the_planned_line() {
    // twice the releases at half the factor: the same plan, the same runs
    let one = KeepUp::default().with(|k| k.seeds = 1);
    let plain = keep_up(&spec(), &opts(), &one, &mut |_| {}).unwrap();
    let mut doubled = opts();
    doubled.release_factor = 2.0;
    let half = one.clone().with(|k| {
        k.max_factor = 0.5;
        k.min_factor = 0.25;
    });
    let d = keep_up(&spec(), &doubled, &half, &mut |_| {}).unwrap();
    assert_eq!(d.trials[0].factor, 0.5);
    assert_eq!(d.trials[0].runs, plain.trials[0].runs);
    let mut bad = opts();
    bad.release_factor = 0.0;
    let e = keep_up(&spec(), &bad, &one, &mut |_| {}).unwrap_err().to_string();
    assert!(e.contains("release factor"), "{e}");
}

#[test]
fn scrapped_lots_do_not_count_as_falling_behind() {
    let mut fab: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(spec()).unwrap()).unwrap();
    for e in fab["equipment"].as_array_mut().unwrap() {
        e["scrap_on_failure"] = 1.0.into();
    }
    let path = std::env::temp_dir().join(format!("wt-keep-up-scrap-{}.json", std::process::id()));
    std::fs::write(&path, fab.to_string()).unwrap();
    let mut o = opts();
    o.horizon_h = 24.0 * 60.0;
    let curve = wafertwin_cli::LoadCurve::default().with(|c| {
        c.factors = vec![0.7];
        c.seeds = 4;
    });
    let r = wafertwin_cli::load_curve(&path, &o, &curve, &mut |_| {}).unwrap();
    std::fs::remove_file(&path).ok();
    let t = &r.lines[0].points[0].trial;
    // several percent of the lots are lost, and the line keeps up all the same
    assert!(t.scrapped() > 0.02 * t.released(), "{} of {}", t.scrapped(), t.released());
    assert!((t.ratio - t.shipped() / (t.released() - t.scrapped())).abs() < 1e-12);
    assert!(t.ratio > 0.98 && t.shipped() < 0.98 * t.released(), "{}", t.ratio);
    for r in &t.runs {
        assert_eq!(r.wip_end - r.wip_from, r.released as i64 - r.shipped as i64 - r.scrapped as i64);
    }
}
