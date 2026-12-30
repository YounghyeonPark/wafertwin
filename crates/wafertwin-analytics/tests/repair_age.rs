//! `FailureFit::repair_age`: whether repairs take longer the older the tool failed.

use wafertwin_analytics::{FitOptions, PmClock, fit_failures, fit_failures_with};
use wafertwin_core::{EventKind, SimEvent};
use wafertwin_numeric::PyRandom;

fn ev(t_h: f64, tool: &str, kind: EventKind, state: Option<&str>) -> SimEvent {
    SimEvent::new(t_h * 60.0, kind).with(|e| {
        e.tool_id = Some(tool.into());
        e.state = state.map(Into::into);
    })
}

/// `n` failures of one tool, Weibull 3 with scale 100 h, each repaired in the hours `repair` answers for its age.
fn log(n: usize, seed: u64, mut repair: impl FnMut(f64, &mut PyRandom) -> f64) -> Vec<SimEvent> {
    let mut rng = PyRandom::new(seed);
    let mut t = 0.0;
    let mut out = vec![ev(0.0, "T-1", EventKind::ToolState, Some("IDLE"))];
    for _ in 0..n {
        let age = rng.weibullvariate(100.0, 3.0);
        t += age;
        out.push(ev(t, "T-1", EventKind::Failure, None));
        t += repair(age, &mut rng);
        out.push(ev(t, "T-1", EventKind::Repair, None));
    }
    out
}

fn p(events: &[SimEvent]) -> f64 {
    fit_failures(events, None).unwrap()[0].repair_age.as_ref().unwrap().p
}

#[test]
fn the_halves_are_split_by_the_age_at_the_failure() {
    // ages 10, 20, .. 80 h in a mixed order, the repair a tenth of the age
    let mut t = 0.0;
    let mut events = vec![ev(0.0, "T-1", EventKind::ToolState, Some("IDLE"))];
    for age in [50.0, 10.0, 80.0, 30.0, 70.0, 20.0, 60.0, 40.0] {
        t += age;
        events.push(ev(t, "T-1", EventKind::Failure, None));
        t += age / 10.0;
        events.push(ev(t, "T-1", EventKind::Repair, None));
    }
    let fit = &fit_failures(&events, None).unwrap()[0];
    let r = fit.repair_age.as_ref().unwrap();
    assert_eq!((r.repairs, r.younger_h, r.older_h, r.split_h, r.oldest_h), (8, 2.5, 6.5, 50.0, 80.0));
    // the one order of 8! that sorts them: 1 / 5,000 at least, and hardly more
    assert!((0.0002..=0.0006).contains(&r.p), "{}", r.p);
    // a failure not repaired yet does not count, and seven repairs are too few
    let open = &events[..events.len() - 1];
    assert!(fit_failures(open, None).unwrap()[0].repair_age.is_none());
}

#[test]
fn damage_by_wear_shows_and_damage_at_random_does_not() {
    let mean = |m: f64, rng: &mut PyRandom| rng.expovariate(1.0 / m);
    let worn = |seed| {
        p(&log(150, seed, |age, r| if age > 100.0 && r.random() < 0.28 { mean(168.0, r) } else { mean(3.4, r) }))
    };
    let random = |seed| p(&log(150, seed, |_, r| if r.random() < 0.1 { mean(168.0, r) } else { mean(3.4, r) }));
    let low = |f: &dyn Fn(u64) -> f64| (0..60).filter(|&s| f(s) < 0.05).count();
    assert!(low(&worn) >= 55, "{}", low(&worn));
    // 3 of 60 expected; 8 or more has a probability below 1 %
    assert!(low(&random) < 8, "{}", low(&random));
}

#[test]
fn a_pm_takes_its_share_off_the_age() {
    // a PM after 60 h, a failure 30 h later: age 30 h as good as new, 90 h untouched
    let mut t = 0.0;
    let mut events = vec![ev(0.0, "T-1", EventKind::ToolState, Some("IDLE"))];
    for _ in 0..8 {
        t += 60.0;
        events.push(ev(t, "T-1", EventKind::ToolState, Some("PM")));
        t += 1.0;
        events.push(ev(t, "T-1", EventKind::ToolState, Some("IDLE")));
        t += 30.0;
        events.push(ev(t, "T-1", EventKind::Failure, None));
        t += 2.0;
        events.push(ev(t, "T-1", EventKind::Repair, None));
    }
    let oldest = |r: f64, clock: PmClock| {
        let o = FitOptions::default().with(|o| {
            o.restoration = Some(r);
            o.pm_clock = clock;
        });
        fit_failures_with(&events, None, &o).unwrap()[0].repair_age.clone().unwrap()
    };
    assert_eq!(oldest(1.0, PmClock::Stops).oldest_h, 30.0);
    assert_eq!(oldest(0.5, PmClock::Stops).oldest_h, 60.0);
    assert_eq!(oldest(0.0, PmClock::Runs).oldest_h, 91.0);
    // nothing to tell apart: every order is as good
    assert_eq!(oldest(1.0, PmClock::Stops).p, 1.0);
}
