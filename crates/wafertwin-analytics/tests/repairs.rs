//! `FailureFit::repairs`: the usual repairs and the failures that damage the tool, and `apply_fit`.

use wafertwin_analytics::{FailureFit, MajorFit, apply_fit, fit_failures};
use wafertwin_core::{EquipmentType, EventKind, FailureDist, Maintenance, RepairDist, SimEvent, Validate};
use wafertwin_numeric::PyRandom;
use wafertwin_numeric::math::ln;

fn ev(t_h: f64, kind: EventKind, state: Option<&str>) -> SimEvent {
    SimEvent::new(t_h * 60.0, kind).with(|e| {
        e.tool_id = Some("T-1".into());
        e.state = state.map(Into::into);
    })
}

/// `n` failures of one tool, Weibull 3 with scale 100 h, each repaired in the hours `repair` answers for its age.
fn fit(n: usize, seed: u64, mut repair: impl FnMut(f64, &mut PyRandom) -> f64) -> FailureFit {
    let mut rng = PyRandom::new(seed);
    let mut t = 0.0;
    let mut out = vec![ev(0.0, EventKind::ToolState, Some("IDLE"))];
    for _ in 0..n {
        let age = rng.weibullvariate(100.0, 3.0);
        t += age;
        out.push(ev(t, EventKind::Failure, None));
        t += repair(age, &mut rng);
        out.push(ev(t, EventKind::Repair, None));
    }
    fit_failures(&out, None).unwrap().remove(0)
}

/// A repair of mean `m` hours, CV 0.5.
fn usual(m: f64, r: &mut PyRandom) -> f64 {
    let s2 = ln(1.25);
    r.lognormvariate(ln(m) - s2 / 2.0, s2.sqrt())
}

fn major(f: &FailureFit) -> Option<&MajorFit> {
    f.repairs.as_ref().unwrap().major.as_ref()
}

const SEEDS: u64 = 60;

#[test]
fn one_kind_of_repair_shows_no_major_failures() {
    let mut false_ones = [0; 2];
    for seed in 0..SEEDS {
        let f = fit(100, seed, |_, r| usual(3.4, r));
        let r = f.repairs.as_ref().unwrap();
        assert!((r.mttr_h / 3.4 - 1.0).abs() < 0.2 && (r.cv - 0.5).abs() < 0.15, "{r:?}");
        assert_eq!(r.dist, RepairDist::Lognormal);
        false_ones[0] += u32::from(r.major.is_some());
        let f = fit(100, seed, |_, r| r.expovariate(1.0 / 3.4));
        assert_eq!(f.repairs.as_ref().unwrap().dist, RepairDist::Exponential);
        false_ones[1] += u32::from(major(&f).is_some());
    }
    assert!(false_ones.iter().all(|&n| n <= 2), "{false_ones:?}");
}

#[test]
fn damage_at_random_is_found_without_a_start_age() {
    let (mut found, mut aged, mut p_in, mut h_in) = (0, 0, 0, 0);
    for seed in 0..SEEDS {
        let f = fit(100, seed, |_, r| if r.random() < 0.1 { usual(168.0, r) } else { usual(3.4, r) });
        let Some(m) = major(&f) else { continue };
        found += 1;
        aged += u32::from(m.from_age_h > 0.0);
        p_in += u32::from(m.probability_ci95[0] <= 0.1 && 0.1 <= m.probability_ci95[1]);
        h_in += u32::from(m.mttr_ci95[0] <= 168.0 && 168.0 <= m.mttr_ci95[1]);
    }
    println!("{found} {aged} {p_in} {h_in}");
    assert!(found >= 59 && aged <= 8 && p_in >= 52 && h_in >= 52, "{found} {aged} {p_in} {h_in}");
}

#[test]
fn damage_by_wear_shows_its_start_age() {
    let (mut found, mut aged, mut a_in, mut p_in, mut off) = (0, 0, 0, 0, 0.0);
    for seed in 0..SEEDS {
        let wear = |age: f64, r: &mut PyRandom| {
            if age >= 110.0 && r.random() < 0.5 { usual(168.0, r) } else { usual(3.4, r) }
        };
        let f = fit(150, seed, wear);
        let Some(m) = major(&f) else { continue };
        found += 1;
        let Some([lo, hi]) = m.from_age_ci95 else { continue };
        aged += 1;
        a_in += u32::from(lo <= 110.0 && 110.0 <= hi);
        p_in += u32::from(m.probability_ci95[0] <= 0.5 && 0.5 <= m.probability_ci95[1]);
        off += m.from_age_h - 110.0;
    }
    println!("{found} {aged} {a_in} {p_in} {}", off / f64::from(aged));
    assert!(found == 60 && aged >= 57 && a_in >= 52 && p_in >= 50, "{found} {aged} {a_in} {p_in}");
    assert!((off / f64::from(aged)).abs() < 2.0, "{off}");
}

#[test]
fn a_fit_becomes_an_equipment_type() {
    let f = fit(300, 3, |age, r| if age >= 110.0 && r.random() < 0.5 { usual(168.0, r) } else { usual(3.4, r) });
    let mut eq = EquipmentType::default();
    eq.id = "T".into();
    eq.name = "T".into();
    eq.footprint_m = (1.0, 1.0);
    eq.pm = vec![Maintenance::default().with(|m| {
        m.name = "clean".into();
        m.every_h = Some(100.0);
        m.duration_h = 1.0;
        m.as_good_as_new = true;
    })];
    let out = apply_fit(&eq, &f, 0.05);
    let mut issues = Vec::new();
    out.check("", &mut issues);
    assert!(issues.is_empty(), "{issues:?}");
    assert_eq!((out.failure_dist, out.repair_dist), (FailureDist::Weibull, RepairDist::Lognormal));
    // Weibull 3, scale 100: mean 89.3 h
    assert!((out.mtbf_h.unwrap() / 89.3 - 1.0).abs() < 0.08 && (out.weibull_shape - 3.0).abs() < 0.4);
    let m = out.major_failure.as_ref().unwrap();
    assert!((m.from_age_h - 110.0).abs() < 5.0 && (m.probability - 0.5).abs() < 0.15, "{m:?}");
    // no PM seen: the plan stays as it is
    assert_eq!(out.pm, eq.pm);
    let seen = {
        let mut v = f.clone();
        v.restoration = Some(0.4);
        v
    };
    let pm = &apply_fit(&eq, &seen, 0.05).pm[0];
    assert_eq!((pm.as_good_as_new, pm.restoration), (false, Some(0.4)));
    // random failures: the rate seen, whatever shape was fitted
    let random = {
        let mut v = seen;
        v.ageing_p = Some(0.4);
        v
    };
    let out = apply_fit(&eq, &random, 0.05);
    assert_eq!((out.failure_dist, &out.pm), (FailureDist::Exponential, &eq.pm));
}
