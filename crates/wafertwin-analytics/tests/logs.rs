//! Several logs fitted together (`fit_failures_in`) and whether they agree.

use std::collections::BTreeMap;

use wafertwin_analytics::{
    AnalyticsError, FailureFit, FailureLog, FitOptions, PmClock, SelectOptions, Service, combined_start_p, down_times,
    down_times_in, down_times_of, fit_failures_in, fit_failures_with, frequent_failers, select_failure_models_in,
    service_draft, silent_tools,
};
use wafertwin_core::{EventKind, SimEvent};
use wafertwin_numeric::PyRandom;

const END_H: f64 = 3000.0;

fn ev(tool: &str, t_h: f64, kind: EventKind, state: Option<&str>) -> SimEvent {
    SimEvent::new(t_h * 60.0, kind).with(|e| {
        e.tool_id = Some(tool.into());
        e.state = state.map(Into::into);
    })
}

/// A tool of Weibull `shape` / `scale`, exponential repairs of mean `mttr`
/// and a 2 h PM every 60 h that takes half its age, up to [`END_H`].
fn tool(id: &str, shape: f64, scale: f64, mttr: f64, r: &mut PyRandom) -> Vec<SimEvent> {
    let mut out = vec![ev(id, 0.0, EventKind::ToolState, Some("IDLE"))];
    let (mut t, mut age, mut due) = (0.0, 0.0, 60.0);
    // the life left at age `a`
    let draw =
        |a: f64, r: &mut PyRandom| ((a / scale).powf(shape) - (1.0 - r.random()).ln()).powf(1.0 / shape) * scale - a;
    let mut left = draw(age, r);
    while t < END_H {
        if t + left < due {
            t += left;
            out.push(ev(id, t, EventKind::Failure, None));
            out.push(ev(id, t, EventKind::ToolState, Some("DOWN")));
            t += r.expovariate(1.0 / mttr);
            out.push(ev(id, t, EventKind::Repair, None));
            out.push(ev(id, t, EventKind::ToolState, Some("IDLE")));
            age = 0.0;
        } else {
            let at = due.max(t);
            age = (age + at - t) / 2.0;
            out.push(ev(id, at, EventKind::ToolState, Some("PM")));
            t = at + 2.0;
            out.push(ev(id, t, EventKind::ToolState, Some("IDLE")));
            due += 60.0;
        }
        left = draw(age, r);
    }
    out.retain(|e| e.t <= END_H * 60.0);
    out.push(ev(id, END_H, EventKind::Alarm, None));
    out
}

/// A log of `n` such tools, in time order.
fn log(names: &[&str], shape: f64, scale: f64, mttr: f64, seed: u64) -> Vec<SimEvent> {
    let mut r = PyRandom::new(seed);
    let mut out: Vec<SimEvent> = names.iter().flat_map(|id| tool(id, shape, scale, mttr, &mut r)).collect();
    out.sort_by(|a, b| a.t.total_cmp(&b.t));
    out
}

fn pooled(logs: &[Vec<SimEvent>], options: &FitOptions) -> FailureFit {
    let logs: Vec<FailureLog> = logs.iter().map(|l| FailureLog::of(l)).collect();
    fit_failures_in(&logs, None, options).unwrap().remove(0)
}

fn close(a: Option<f64>, b: Option<f64>) -> bool {
    (a.unwrap() - b.unwrap()).abs() < 2e-3 * b.unwrap().abs()
}

#[test]
fn two_logs_give_the_fit_of_one_log_with_both_tools() {
    let (a, b) = (log(&["T-1", "T-2"], 3.0, 90.0, 5.0, 1), log(&["T-3"], 3.0, 90.0, 5.0, 2));
    let mut both = [a.clone(), b.clone()].concat();
    both.sort_by(|a, b| a.t.total_cmp(&b.t));
    for clock in [PmClock::Stops, PmClock::Runs] {
        let o = FitOptions::default().with(|o| o.pm_clock = clock);
        let two = pooled(&[a.clone(), b.clone()], &o);
        let one = fit_failures_with(&both, None, &o).unwrap().remove(0);
        assert_eq!((two.tools, two.failures, two.pms), (3, one.failures, one.pms));
        assert!(close(two.shape, one.shape) && close(two.scale_h, one.scale_h), "{two:?} {one:?}");
        assert!(one.agreement.is_none());
        // the failures expected add up to those seen
        let g = two.agreement.unwrap();
        assert_eq!(g.logs.iter().map(|l| (l.log, l.tools)).collect::<Vec<_>>(), [(0, 2), (1, 1)]);
        let expected: f64 = g.logs.iter().map(|l| l.expected_failures).sum();
        assert!((expected - two.failures as f64).abs() < 0.02, "{g:?}");
    }
    // a tool id in two logs is two tools
    let same = log(&["T-1"], 3.0, 90.0, 5.0, 2);
    let (x, y) =
        (pooled(&[a.clone(), same.clone()], &FitOptions::default()), pooled(&[a.clone(), b], &FitOptions::default()));
    let unnamed = |mut f: FailureFit| {
        f.tool_spread.iter_mut().flat_map(|s| &mut s.tools).for_each(|t| t.tool.clear());
        f
    };
    assert_eq!(unnamed(x), unnamed(y));
    // the mean repair hours are of all repairs
    let d = down_times_in(&[FailureLog::of(&a), FailureLog::of(&same)], None).unwrap().remove(0);
    let one = down_times(&both, None).unwrap().remove(0);
    assert_eq!((d.tools, d.repairs, d.pms), (3, one.repairs, one.pms));
    assert!(close(d.mttr_h, one.mttr_h) && close(d.pm_h, Some(2.0)));
}

#[test]
fn each_log_may_name_its_tools_its_own_way() {
    let a = log(&["LITHO-1"], 2.0, 60.0, 5.0, 1);
    let b = log(&["X7", "X8"], 2.0, 60.0, 5.0, 2);
    let names = BTreeMap::from([("X7".to_string(), "LITHO".to_string()), ("X8".into(), "ETCH".into())]);
    let logs = [FailureLog::of(&a), FailureLog::of(&b).keyed(names)];
    let fits = fit_failures_in(&logs, None, &FitOptions::default()).unwrap();
    assert_eq!(fits.iter().map(|f| (f.key.as_str(), f.tools)).collect::<Vec<_>>(), [("ETCH", 1), ("LITHO", 2)]);
    // only one log has ETCH: nothing to agree with
    assert!(fits[0].agreement.is_none() && fits[1].agreement.is_some());
    // chosen among the readings, the same tools
    let chosen = select_failure_models_in(&logs, None, &SelectOptions::default()).unwrap();
    assert!(chosen.iter().all(|c| c.fit.agreement.is_some() == (c.fit.key == "LITHO")));
    let partial = FailureLog::of(&b).keyed(BTreeMap::from([("X7".to_string(), "LITHO".to_string())]));
    let e = fit_failures_in(&[partial], None, &FitOptions::default()).unwrap_err();
    assert!(matches!(e, AnalyticsError::UnknownTool(t) if t == "X8"));
}

#[test]
fn logs_of_one_model_agree_and_others_do_not() {
    const N: u64 = 200;
    const THREADS: u64 = 8;
    // false alarms at 5 %, then logs of which the last fails 40 % sooner, or takes twice as long to repair
    let cases = [(90.0, 5.0), (54.0, 5.0), (90.0, 10.0)];
    let part = |from: u64| {
        let mut hits = [[0; 2]; 3];
        for seed in (from..N).step_by(THREADS as usize) {
            for (hits, (scale, mttr)) in hits.iter_mut().zip(cases) {
                let logs = [
                    log(&["T-1"], 3.0, 90.0, 5.0, 10 * seed),
                    log(&["T-1"], 3.0, 90.0, 5.0, 10 * seed + 1),
                    log(&["T-1"], 3.0, scale, mttr, 10 * seed + 2),
                ];
                let g = pooled(&logs, &FitOptions::default().with(|o| o.restoration = Some(0.5))).agreement.unwrap();
                hits[0] += u32::from(g.failures_p.unwrap() < 0.05);
                hits[1] += u32::from(g.repairs_p.unwrap() < 0.05);
            }
        }
        hits
    };
    let mut hits = [[0; 2]; 3];
    std::thread::scope(|s| {
        let parts: Vec<_> = (0..THREADS).map(|k| s.spawn(move || part(k))).collect();
        for h in parts {
            for (a, b) in hits.iter_mut().flatten().zip(h.join().unwrap().into_iter().flatten()) {
                *a += b;
            }
        }
    });
    let [alike, sooner, slower] = hits;
    println!("{alike:?} {sooner:?} {slower:?}");
    assert!(alike.iter().all(|&n| n <= 18), "{alike:?}");
    assert!(sooner[0] >= 150 && sooner[1] <= 18, "{sooner:?}");
    assert!(slower[1] >= 100 && slower[0] <= 18, "{slower:?}");
}

/// `events` cut into logs at the hours `at`, each from its own minute 0 if `restart`.
fn cut(events: &[SimEvent], at: &[f64], restart: bool) -> Vec<FailureLog> {
    let mut logs = Vec::new();
    let (mut rest, mut from) = (events, 0.0);
    for h in at.iter().copied().chain([f64::INFINITY]) {
        let (now, later) = rest.split_at(rest.partition_point(|e| e.t <= h * 60.0));
        let moved: Vec<SimEvent> = now.iter().map(|e| e.clone().with(|e| e.t -= from)).collect();
        logs.push(FailureLog::of(&moved));
        if restart {
            from = now.last().unwrap().t;
        }
        rest = later;
    }
    logs
}

fn joined(logs: Vec<FailureLog>) -> FailureLog {
    logs.into_iter().reduce(|a, b| a.then(b).unwrap()).unwrap()
}

/// The hours at which `e` holds for two events in a row.
fn between(events: &[SimEvent], e: impl Fn(&SimEvent) -> bool) -> f64 {
    let i = events.iter().skip(200).position(e).unwrap() + 200;
    let next = events[i..].iter().find(|e| e.t > events[i].t).unwrap();
    (events[i].t + next.t) / 120.0
}

#[test]
fn a_log_that_carries_on_gives_the_fit_of_the_log_not_cut() {
    let whole = log(&["T-1", "T-2", "T-3"], 3.0, 90.0, 5.0, 1);
    // cut while all run, in a repair, in a PM, and in all of them
    let down = between(&whole, |e| e.kind == EventKind::Failure);
    let in_pm = between(&whole, |e| e.state.as_deref() == Some("PM"));
    let mut all = vec![700.0, down, in_pm, 2500.0];
    all.sort_by(f64::total_cmp);
    let d = down_times(&whole, None).unwrap();
    let check = |clock: PmClock, at: &[f64]| {
        let o = FitOptions::default().with(|o| o.pm_clock = clock);
        let one = fit_failures_with(&whole, None, &o).unwrap().remove(0);
        let apart = fit_failures_in(&cut(&whole, at, false), None, &o).unwrap().remove(0);
        for restart in [false, true] {
            let log = joined(cut(&whole, at, restart));
            assert_eq!((log.parts(), log.events()), (at.len() + 1, whole.len()));
            assert_eq!(down_times_in(std::slice::from_ref(&log), None).unwrap(), d);
            let f = fit_failures_in(&[log], None, &o).unwrap().remove(0);
            assert_eq!((f.tools, f.failures, f.pms), (one.tools, one.failures, one.pms), "{at:?}");
            assert_eq!(f.failures_in_pm, one.failures_in_pm);
            assert!(close(f.shape, one.shape) && close(f.scale_h, one.scale_h), "{f:?} {one:?}");
            assert!(close(f.restoration, one.restoration) && close(f.log_likelihood, one.log_likelihood));
            assert_eq!(f.repair_age, one.repair_age);
            assert_ne!(apart.shape, f.shape);
            // each part still is a log of its own in the test of agreement
            let g = f.agreement.unwrap();
            let parts: Vec<_> = (0..=at.len()).map(|i| (i, 3)).collect();
            assert_eq!(g.logs.iter().map(|l| (l.log, l.tools)).collect::<Vec<_>>(), parts);
            assert_eq!(g.logs.iter().map(|l| l.failures).sum::<usize>(), f.failures);
            let expected: f64 = g.logs.iter().map(|l| l.expected_failures).sum();
            assert!((expected - f.failures as f64).abs() < 0.05, "{g:?}");
        }
    };
    let cuts = [vec![700.0], vec![down], vec![in_pm], all];
    std::thread::scope(|s| {
        for clock in [PmClock::Stops, PmClock::Runs] {
            for at in &cuts {
                let check = &check;
                s.spawn(move || check(clock, at));
            }
        }
    });
}

#[test]
fn a_failure_in_a_pm_over_the_cut_was_due_somewhere_in_the_whole_pm() {
    let idle = |id: &str| ev(id, 0.0, EventKind::ToolState, Some("IDLE"));
    let mut events = vec![idle("T-1"), idle("T-2")];
    for (id, n) in [("T-1", 0.0), ("T-2", 7.0)] {
        for k in 0..6 {
            let t = 100.0 * f64::from(k) + n;
            events.push(ev(id, t + 60.0, EventKind::ToolState, Some("PM")));
            events.push(ev(id, t + 70.0, EventKind::Failure, None));
            events.push(ev(id, t + 70.0, EventKind::ToolState, Some("DOWN")));
            events.push(ev(id, t + 75.0 + f64::from(k), EventKind::Repair, None));
            events.push(ev(id, t + 75.0 + f64::from(k), EventKind::ToolState, Some("IDLE")));
        }
    }
    events.sort_by(|a, b| a.t.total_cmp(&b.t));
    let o = FitOptions::default().with(|o| o.pm_clock = PmClock::Runs);
    let one = fit_failures_with(&events, None, &o).unwrap().remove(0);
    // hour 268: T-1 in its PM, T-2 just in its own; the next log opens with the states
    let mut parts = cut(&events, &[268.0], false);
    let snapshot = ["T-1", "T-2"].map(|id| ev(id, 268.0, EventKind::ToolState, Some("PM")));
    let later: Vec<SimEvent> = events.iter().filter(|e| e.t > 268.0 * 60.0).cloned().collect();
    for next in [parts.pop().unwrap(), FailureLog::of(&[snapshot.to_vec(), later].concat())] {
        let log = parts[0].clone().then(next).unwrap();
        assert_eq!(down_times_in(std::slice::from_ref(&log), None).unwrap(), down_times(&events, None).unwrap());
        let f = fit_failures_in(&[log], None, &o).unwrap().remove(0);
        assert_eq!((f.failures_in_pm, one.failures_in_pm), (12, 12));
        assert!(close(f.shape, one.shape) && close(f.scale_h, one.scale_h), "{f:?} {one:?}");
        assert_eq!(f.agreement.unwrap().logs.iter().map(|l| l.failures).collect::<Vec<_>>(), [4, 8]);
    }
}

#[test]
fn what_a_tool_did_goes_on_unless_it_was_repaired_between_the_logs() {
    let fail = |t: f64| ev("T-1", t, EventKind::Failure, None);
    let up = |id: &str, t: f64| ev(id, t, EventKind::ToolState, Some("IDLE"));
    let repair = |t: f64| ev("T-1", t, EventKind::Repair, None);
    // T-1 breaks down at 100 h and is up when the next log begins at 110 h
    let a = [up("T-1", 0.0), up("T-2", 0.0), fail(100.0)];
    let b = [up("T-1", 110.0), up("T-2", 110.0), fail(150.0), repair(160.0)];
    let fit = |logs: Vec<FailureLog>| {
        let log = joined(logs);
        let d = down_times_in(std::slice::from_ref(&log), None).unwrap().remove(0);
        (fit_failures_in(&[log], None, &FitOptions::default()).unwrap().remove(0), d)
    };
    let (f, d) = fit(vec![FailureLog::of(&a), FailureLog::of(&b)]);
    // T-1 100 + 40 h, T-2 160 h; its repair in between is not one of 60 h
    assert_eq!((f.tools, f.failures, f.exposure_h), (2, 2, 300.0));
    assert_eq!((d.repairs, d.mttr_h), (1, Some(10.0)));
    // broken down till its repair in the next log
    let (f, d) = fit(vec![FailureLog::of(&a), FailureLog::of(&[up("T-2", 110.0), repair(120.0), fail(150.0)])]);
    assert_eq!((f.exposure_h, d.repairs, d.mttr_h), (100.0 + 30.0 + 150.0, 1, Some(20.0)));
    // T-1 not seen in the second log: it ran on
    let logs = [vec![up("T-1", 0.0), up("T-2", 100.0)], vec![up("T-2", 101.0), up("T-2", 200.0)]];
    let last = vec![up("T-1", 201.0), up("T-2", 201.0), fail(251.0), repair(252.0), fail(262.0)];
    let logs = logs.iter().chain([&last]).map(|l| FailureLog::of(l)).collect();
    let (f, _) = fit(logs);
    assert_eq!((f.tools, f.failures, f.exposure_h), (2, 2, 251.0 + 10.0 + 162.0));
    assert_eq!(
        f.agreement.unwrap().logs.iter().map(|l| (l.tools, l.failures)).collect::<Vec<_>>(),
        [(2, 0), (2, 0), (2, 2)]
    );
    // or stayed broken down: the longest repairs show in none of the logs between
    let logs = [vec![up("T-1", 0.0), up("T-2", 0.0), fail(100.0)], vec![up("T-2", 101.0), up("T-2", 200.0)]];
    let last = vec![up("T-2", 201.0), repair(400.0), fail(450.0)];
    let (f, d) = fit(logs.iter().chain([&last]).map(|l| FailureLog::of(l)).collect());
    assert_eq!((f.failures, f.exposure_h, d.mttr_h), (2, 100.0 + 50.0 + 450.0, Some(300.0)));
}

#[test]
fn a_failure_as_a_tools_first_event_says_nothing_about_its_age() {
    // a list of failures and repairs only, begun while the tools ran
    let mut r = PyRandom::new(5);
    let mut events: Vec<SimEvent> = (0..8)
        .flat_map(|i| {
            let id = format!("T-{i}");
            let mut t = 10.0 * r.random();
            let mut out = Vec::new();
            for _ in 0..25 {
                out.push(ev(&id, t, EventKind::Failure, None));
                out.push(ev(&id, t + 5.0, EventKind::Repair, None));
                t += 5.0 + r.weibullvariate(100.0, 3.0);
            }
            out
        })
        .collect();
    events.sort_by(|a, b| a.t.total_cmp(&b.t));
    // while all of them still run
    events.retain(|e| e.t < 1800.0 * 60.0);
    let failures = events.iter().filter(|e| e.kind == EventKind::Failure).count();
    let f = fit_failures_with(&events, None, &FitOptions::default()).unwrap().remove(0);
    assert_eq!((f.tools, f.failures), (8, failures - 8));
    let [low, high] = f.shape_ci95.unwrap();
    assert!(low < 3.0 && 3.0 < high && (90.0..110.0).contains(&f.scale_h.unwrap()), "{f:?}");
    // the repairs themselves were all seen
    let repairs = events.iter().filter(|e| e.kind == EventKind::Repair).count();
    assert_eq!(down_times(&events, None).unwrap()[0].repairs, repairs);
    assert_eq!(f.repair_age.unwrap().repairs, repairs - 8);
}

#[test]
fn a_log_that_does_not_carry_on_is_refused() {
    let every = |h: f64, t: f64| {
        let events: Vec<_> =
            (0..=(100.0 / h) as u32).map(|k| ev("T-1", t + h * f64::from(k), EventKind::Alarm, None)).collect();
        FailureLog::of(&events)
    };
    let at = |t: f64| every(1.0, t);
    let message = |a: FailureLog, b: FailureLog| match a.then(b) {
        Err(AnalyticsError::LogOrder(m)) => m,
        other => panic!("{other:?}"),
    };
    assert!(message(at(0.0), at(125.0)).contains("25 h after the end"));
    assert!(message(at(0.0), at(50.0)).contains("overlaps"));
    // logs of few events are quiet for longer
    assert!(every(20.0, 0.0).then(every(20.0, 125.0)).is_ok());
    assert!(message(every(20.0, 0.0), every(20.0, 161.0)).contains("61 h after the end"));
    assert!(message(at(0.0), FailureLog::default()).contains("without events"));
    let key = |k: &str| BTreeMap::from([("T-1".to_string(), k.to_string())]);
    assert!(message(at(0.0).keyed(key("A")), at(100.0).keyed(key("B"))).contains("another key"));
    assert_eq!(at(0.0).then(at(123.0)).unwrap().span_h(), 200.0);
    // events pushed after go on in the last log
    let mut log = at(0.0).then(at(0.0)).unwrap();
    log.push(&ev("T-1", 300.0, EventKind::Alarm, None));
    assert_eq!((log.parts(), log.span_h()), (2, 300.0));
}

/// The scale at the fitted shape: (sum of x^k - v^k / failures)^(1/k) over stretches from age v to x.
fn scale_of(f: &FailureFit, stretches: &[(f64, f64)]) -> f64 {
    let k = f.shape.unwrap();
    let a: f64 = stretches.iter().map(|(v, x)| x.powf(k) - v.powf(k)).sum();
    (a / f.failures as f64).powf(1.0 / k)
}

#[test]
fn a_tool_in_use_starts_at_its_age_or_after_its_first_repair() {
    let at = |t: f64, kind, state| ev("T-1", t, kind, state);
    let (fail, repair) = (|t| at(t, EventKind::Failure, None), |t| at(t, EventKind::Repair, None));
    // the log begins at hour 100; failures after 10 h (of T-1), 40, 35 and 9 h of running to the end
    let mut events = vec![ev("T-2", 100.0, EventKind::Alarm, None)];
    events.extend([fail(110.0), repair(111.0), fail(151.0), repair(152.0), fail(187.0), repair(188.0), fail(197.0)]);
    let fit = |log: FailureLog| fit_failures_in(&[log], None, &FitOptions::default()).unwrap().remove(0);
    let ages = |a: f64| BTreeMap::from([("T-1".to_string(), a), ("T-2".into(), 5.0)]);
    let known = fit(FailureLog::of(&events).aged(ages(20.0)));
    assert_eq!((known.failures, known.failures_left_out, known.exposure_h), (4, 0, 10.0 + 40.0 + 35.0 + 9.0 + 97.0));
    let scale = scale_of(&known, &[(20.0, 30.0), (0.0, 40.0), (0.0, 35.0), (0.0, 9.0), (5.0, 102.0)]);
    assert!((known.scale_h.unwrap() - scale).abs() < 0.02 * scale, "{known:?} {scale}");
    // not known: T-1 from its first repair on, T-2 not at all
    let after = |f: FailureFit| {
        assert_eq!((f.tools, f.failures, f.failures_left_out, f.exposure_h), (2, 3, 1, 40.0 + 35.0 + 9.0));
        assert_eq!(f.repair_age, None);
        let scale = scale_of(&f, &[(0.0, 40.0), (0.0, 35.0), (0.0, 9.0)]);
        assert!((f.scale_h.unwrap() - scale).abs() < 0.01 * scale, "{f:?} {scale}");
    };
    after(fit(FailureLog::of(&events).in_use()));
    after(fit(FailureLog::of(&events).aged(ages(f64::NAN).into_iter().chain([("T-2".into(), -1.0)]).collect())));
    // the other tool's age is still taken
    let one = fit(FailureLog::of(&events).aged(BTreeMap::from([("T-2".to_string(), 5.0)])).in_use());
    assert_eq!((one.failures, one.exposure_h), (3, 40.0 + 35.0 + 9.0 + 97.0));
}

#[test]
fn a_tool_down_where_the_log_begins_is_new_after_its_repair() {
    let mut events = vec![ev("T-1", 0.0, EventKind::ToolState, Some("DOWN"))];
    for (k, t) in [30.0, 71.0, 107.0].into_iter().enumerate() {
        events.push(ev("T-1", t, EventKind::Repair, None));
        events.push(ev("T-1", t + 40.0 - 5.0 * k as f64, EventKind::Failure, None));
    }
    for log in [FailureLog::of(&events), FailureLog::of(&events).in_use()] {
        let f = fit_failures_in(&[log], None, &FitOptions::default()).unwrap().remove(0);
        assert_eq!((f.failures, f.failures_left_out, f.exposure_h), (3, 0, 40.0 + 35.0 + 30.0));
    }
}

#[test]
fn a_pm_known_to_restore_all_ends_an_unknown_age() {
    let state = |t: f64, s| ev("T-1", t, EventKind::ToolState, Some(s));
    let (fail, repair) = (|t| ev("T-1", t, EventKind::Failure, None), |t| ev("T-1", t, EventKind::Repair, None));
    let events = [
        state(0.0, "IDLE"),
        fail(10.0),
        repair(11.0),
        state(20.0, "PM"),
        state(22.0, "IDLE"),
        fail(52.0),
        repair(53.0),
        fail(93.0),
    ];
    let of = |events: &[SimEvent], r: Option<f64>| {
        let o = FitOptions::default().with(|o| o.restoration = r);
        let f = fit_failures_in(&[FailureLog::of(events).in_use()], None, &o).unwrap().remove(0);
        (f.failures, f.failures_left_out, f.exposure_h)
    };
    for r in [None, Some(0.5), Some(1.0)] {
        assert_eq!(of(&events, r), (2, 1, 9.0 + 30.0 + 40.0));
        // begun after the repair: a PM that may leave an age does not tell it
        let later = if r == Some(1.0) { (2, 0, 30.0 + 40.0) } else { (1, 1, 40.0) };
        assert_eq!(of(&events[3..], r), later);
    }
}

#[test]
fn ages_hold_for_logs_joined() {
    let whole = log(&["T-1", "T-2", "T-3"], 3.0, 90.0, 5.0, 4);
    let fit = |log: FailureLog| fit_failures_in(&[log], None, &FitOptions::default()).unwrap().remove(0);
    let age = |a: f64| BTreeMap::from([("T-1".to_string(), a), ("T-2".into(), a), ("T-3".into(), a)]);
    for (one, parts) in [
        (FailureLog::of(&whole).in_use(), cut(&whole, &[30.0, 1500.0], true)),
        (FailureLog::of(&whole).aged(age(50.0)), cut(&whole, &[30.0, 1500.0], true)),
    ] {
        let aged = one.clone();
        let one = fit(one);
        // an age given to a later part is not needed: the tool brings its own
        let mut parts = parts.into_iter();
        let first = parts.next().unwrap();
        let first = if one.failures_left_out > 0 { first.in_use() } else { first.aged(age(50.0)) };
        let two = fit(parts.fold(first, |a, b| a.then(b.aged(age(7.0))).unwrap()));
        assert_eq!((two.failures, two.failures_left_out), (one.failures, one.failures_left_out));
        assert!(close(two.shape, one.shape) && close(two.scale_h, one.scale_h), "{two:?} {one:?}");
        assert!(aged.has("T-1") && !aged.has("T-9"));
    }
    // a tool the first log does not show comes with what its own log says
    let part = |id: &str, t: f64| {
        FailureLog::of(&[ev(id, t, EventKind::Alarm, None), ev(id, t + 10.0, EventKind::Alarm, None)])
    };
    let exposure = |b: FailureLog| fit(part("T-1", 0.0).then(b).unwrap()).exposure_h;
    assert_eq!(exposure(part("T-2", 10.0)), 20.0 + 10.0);
    assert_eq!(exposure(part("T-2", 10.0).in_use()), 20.0);
    assert_eq!(fit(part("T-1", 0.0).in_use().then(part("T-2", 10.0)).unwrap()).exposure_h, 10.0);
}

#[test]
fn a_log_of_tools_in_use_is_biased_when_they_are_taken_as_new() {
    // 30 tools that fail every five months, seen for a year after three years of use
    let run = |seed: u64| {
        let (mut r, mut events, mut ages) = (PyRandom::new(seed), Vec::new(), BTreeMap::new());
        for i in 0..30 {
            let id = format!("T-{i}");
            let (mut t, mut last) = (-3.0 * 8640.0, -3.0 * 8640.0);
            events.push(ev(&id, 0.0, EventKind::ToolState, Some("IDLE")));
            loop {
                t += r.weibullvariate(4000.0, 3.0);
                if t > 8640.0 {
                    break;
                }
                if t > 0.0 {
                    events.push(ev(&id, t, EventKind::Failure, None));
                    events.push(ev(&id, t, EventKind::Repair, None));
                } else {
                    last = t;
                }
            }
            ages.insert(id, -last);
        }
        events.push(ev("T-0", 8640.0, EventKind::Alarm, None));
        events.sort_by(|a, b| a.t.total_cmp(&b.t));
        let log = FailureLog::of(&events);
        let fits = [log.clone(), log.clone().aged(ages), log.in_use()]
            .map(|log| fit_failures_in(&[log], None, &FitOptions::default()).unwrap().remove(0));
        // taken as new, they do not look it
        assert!(fits[0].start_p.unwrap() < 0.01 && fits[1].start_p.is_none() && fits[2].start_p.is_none());
        fits.map(|f| f.shape_ci95.unwrap()).map(|[a, b]| u32::from(a < 3.0 && 3.0 < b))
    };
    // how often the 95 % interval holds the shape
    let hits = (0..40).map(run).fold([0; 3], |a, b| [a[0] + b[0], a[1] + b[1], a[2] + b[2]]);
    println!("{hits:?}");
    assert!(hits[0] <= 4 && hits[1] >= 34 && hits[2] >= 34, "{hits:?}");
}

fn serving(id: &str, from: Option<f64>, to: Option<f64>) -> BTreeMap<String, Service> {
    BTreeMap::from([(id.to_string(), Service::new(from, to))])
}

#[test]
fn a_tool_counts_only_while_in_service() {
    let at = |t: f64, kind| ev("T-1", t, kind, None);
    let (fail, repair) = (EventKind::Failure, EventKind::Repair);
    let mut events = vec![ev("T-1", 0.0, EventKind::ToolState, Some("IDLE")), ev("T-2", 0.0, EventKind::Alarm, None)];
    events.extend([
        at(10.0, fail),
        at(20.0, repair),
        at(60.0, fail),
        at(70.0, repair),
        at(95.0, fail),
        at(99.0, repair),
    ]);
    events.push(ev("T-2", 200.0, EventKind::Alarm, None));
    let fit = |log: FailureLog| {
        let f = fit_failures_in(&[log], None, &FitOptions::default()).unwrap().remove(0);
        (f.failures, f.exposure_h - 200.0)
    };
    let of = |from, to| fit(FailureLog::of(&events).serving(serving("T-1", from, to)));
    assert_eq!(fit(FailureLog::of(&events)), (3, 10.0 + 40.0 + 25.0 + 101.0));
    assert_eq!(of(None, Some(120.0)), (3, 10.0 + 40.0 + 25.0 + 21.0));
    assert_eq!(of(Some(-5.0), Some(80.0)), (2, 10.0 + 40.0 + 10.0));
    // installed as new while the log runs, whatever is said of the others
    assert_eq!(of(Some(30.0), Some(80.0)), (1, 30.0 + 10.0));
    let log = FailureLog::of(&events).serving(serving("T-1", Some(30.0), Some(98.0))).in_use();
    let f = fit_failures_in(&[log], None, &FitOptions::default()).unwrap().remove(0);
    assert_eq!((f.failures, f.exposure_h), (2, 30.0 + 25.0));
    // or at an age
    let aged = FailureLog::of(&events)
        .serving(serving("T-1", Some(30.0), Some(98.0)))
        .aged(BTreeMap::from([("T-1".to_string(), 50.0)]));
    let f = fit_failures_in(&[aged], None, &FitOptions::default()).unwrap().remove(0);
    let scale = scale_of(&f, &[(50.0, 80.0), (0.0, 25.0), (0.0, 200.0)]);
    assert!((f.scale_h.unwrap() - scale).abs() < 0.01 * scale, "{f:?} {scale}");
    // repairs outside of it do not count either
    let down = |log: FailureLog| down_times_in(&[log], None).unwrap()[0].repairs;
    assert_eq!(down(FailureLog::of(&events).serving(serving("T-1", Some(30.0), Some(98.0)))), 1);
    // joined logs: the hours of the first go for all, of a later one for that one's own clock
    for restart in [false, true] {
        for at in [65.0, 75.0, 97.0] {
            let one = FailureLog::of(&events).serving(serving("T-1", Some(5.0), Some(80.0)));
            let mut parts = cut(&events, &[at], restart).into_iter();
            let (a, b) = (parts.next().unwrap(), parts.next().unwrap());
            assert_eq!(
                fit(a.clone().serving(serving("T-1", Some(5.0), Some(80.0))).then(b.clone()).unwrap()),
                fit(one)
            );
            // the second log's clock starts at the first one's last event
            let from = if restart { a.span_h() } else { 0.0 };
            let late = b.serving(serving("T-1", None, Some(150.0 - from)));
            assert_eq!(fit(a.then(late).unwrap()), of(None, Some(150.0)));
        }
    }
    assert!(!Service::new(Some(3.0), Some(3.0)).is_valid() && Service::default().is_valid());
}

#[test]
fn a_tool_taken_out_shows_by_its_silence() {
    // 40 tools with an event every 20 h at random for a year; tool 0 stops after half of it, tool 1 lies broken down
    let events = |seed: u64| {
        let mut r = PyRandom::new(seed);
        let mut out = Vec::new();
        for i in 0..40 {
            let (id, end) = (format!("T-{i}"), if i < 2 { 4320.0 } else { 8640.0 });
            let mut t = 0.0;
            while t < end {
                out.push(ev(&id, t, EventKind::Alarm, None));
                t += r.expovariate(1.0 / 20.0);
            }
        }
        out.push(ev("T-1", 4320.0, EventKind::Failure, None));
        out.sort_by(|a, b| a.t.total_cmp(&b.t));
        out
    };
    let mut others = 0;
    for seed in 0..100 {
        let log = FailureLog::of(&events(seed));
        let found = silent_tools(std::slice::from_ref(&log), 0.05);
        assert_eq!((found[0].tool.as_str(), found[0].log), ("T-0", 0), "{found:?}");
        assert!((found[0].last_h + found[0].silent_h - 8640.0).abs() < 40.0 && found[0].longest_h < 400.0);
        others += found.len() - 1;
        assert!(silent_tools(&[log.serving(serving("T-0", None, Some(4320.0)))], 0.05).len() < found.len());
    }
    // 5 of 100 logs may name another by chance
    assert!(others <= 9, "{others}");
    // cut in two: the silence is that of the whole
    let whole = FailureLog::of(&events(1));
    let log = joined(cut(&events(1), &[5000.0], false));
    assert_eq!(silent_tools(&[log], 0.05), silent_tools(&[whole], 0.05));
}

#[test]
fn a_draft_of_service_times_ends_silent_tools_at_their_last_event() {
    // T-0 is repaired at minute 120,003 and then gone; T-1 and T-2 run on
    let mut events: Vec<SimEvent> = (0..400)
        .flat_map(|i| {
            (0..3).map(move |k| ev(&format!("T-{k}"), f64::from(i) * 10.0 + f64::from(k), EventKind::Alarm, None))
        })
        .filter(|e| e.tool_id.as_deref() != Some("T-0") || e.t < 119_000.0)
        .collect();
    events.push(ev("T-0", 1995.0, EventKind::Failure, None));
    events.push(ev("T-0", 2000.05, EventKind::Repair, None));
    events.sort_by(|a, b| a.t.total_cmp(&b.t));
    // the times given stay, but for a tool the log does not show
    let mut given = serving("T-1", Some(10.0), None);
    given.extend(serving("GONE", None, Some(5.0)));
    let logs = [FailureLog::of(&events[..30]), FailureLog::of(&events).serving(given)];
    let silent = silent_tools(&logs, 0.05);
    assert_eq!(silent.iter().map(|s| (s.log, s.tool.as_str())).collect::<Vec<_>>(), [(1, "T-0")], "{silent:?}");
    assert!(silent[0].to_h * 60.0 >= 120_003.0 && silent[0].to_h * 60.0 < 120_009.1, "{silent:?}");
    let draft = service_draft(&logs, &silent);
    let mut want = serving("T-0", None, Some(silent[0].to_h));
    want.extend(serving("T-1", Some(10.0), None));
    assert_eq!(draft, [BTreeMap::new(), want.clone()]);
    assert_eq!(serde_json::to_string(&draft[1]["T-1"]).unwrap(), r#"{"from_h":10.0}"#);
    // with it nobody is silent, and the last repair still counts
    let served = FailureLog::of(&events).serving(want);
    assert!(silent_tools(std::slice::from_ref(&served), 0.05).is_empty());
    assert_eq!(down_times_in(&[served], None).unwrap()[0].repairs, 1);
    // joined logs have one draft, on the clock of the first
    let parts = cut(&events, &[500.0], true);
    let log = joined(parts);
    let silent_too = silent_tools(std::slice::from_ref(&log), 0.05);
    assert!((silent_too[0].to_h - silent[0].to_h).abs() < 0.11, "{silent_too:?}");
}

#[test]
fn a_tool_that_fails_often_is_named_and_does_not_hide_the_ageing() {
    // 10 tools of shape 3, one of them with the scale of `bad`
    const N: u64 = 100;
    let run = |bad: f64, seed: u64| {
        let names: Vec<String> = (1..10).map(|i| format!("T-{i}")).collect();
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        let mut events = log(&names, 3.0, 300.0, 5.0, 2 * seed);
        events.extend(log(&["T-0"], 3.0, bad, 5.0, 2 * seed + 1));
        events.sort_by(|a, b| a.t.total_cmp(&b.t));
        let options = FitOptions::default().with(|o| o.restoration = Some(0.5));
        let fits = fit_failures_with(&events, None, &options).unwrap();
        let named: Vec<String> = frequent_failers(&fits, 0.05).into_iter().map(|f| f.share.tool).collect();
        let s = fits[0].tool_spread.clone().unwrap();
        assert_eq!(s.tools.iter().map(|t| t.failures).sum::<usize>(), fits[0].failures);
        let expected: f64 = s.tools.iter().map(|t| t.expected_failures).sum();
        assert!((expected - fits[0].failures as f64).abs() < 0.06);
        (fits[0].clone(), s, named)
    };
    // the seeds over 8 threads
    let runs = |bad: f64| {
        std::thread::scope(|s| {
            let run = &run;
            let part = |k: u64| s.spawn(move || (k..N).step_by(8).map(|seed| run(bad, seed)).collect::<Vec<_>>());
            let parts: Vec<_> = (0..8).map(part).collect();
            parts.into_iter().flat_map(|p| p.join().unwrap()).collect::<Vec<_>>()
        })
    };
    let holds = |ci: [f64; 2]| ci[0] <= 3.0 && 3.0 <= ci[1];
    let (mut differ, mut named) = (0, 0);
    for (_, s, names) in runs(300.0) {
        differ += u32::from(s.p < 0.05);
        named += u32::from(!names.is_empty());
    }
    println!("alike: {differ} {named}");
    assert!(differ <= 11 && named <= 11, "{differ} {named}");
    let (mut found, mut one, mut all) = (0, 0, 0);
    for (f, s, names) in runs(100.0) {
        found += u32::from(s.p < 0.05 && names == ["T-0"]);
        one += u32::from(holds(s.shape_ci95));
        all += u32::from(holds(f.shape_ci95.unwrap()));
        assert!(s.shape > f.shape.unwrap() - 0.01);
    }
    println!("one bad: found {found}, intervals {one} {all}");
    assert!(found >= 90 && one >= 88 && all <= 30, "{found} {one} {all}");
}

#[test]
fn tools_set_apart_get_a_fit_of_their_own() {
    // two logs of 6 tools of shape 3, one with a fifth of the life in the first, two worse than usual in the second
    let of = |bad: &[(&str, f64)], seed: u64| {
        let names: Vec<String> = (bad.len()..6).map(|i| format!("T-{i}")).collect();
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        let mut events = log(&names, 3.0, 300.0, 5.0, seed);
        for (i, &(id, scale)) in bad.iter().enumerate() {
            events.extend(log(&[id], 3.0, scale, 5.0, seed + 100 + i as u64));
        }
        events.sort_by(|a, b| a.t.total_cmp(&b.t));
        FailureLog::of(&events)
    };
    let logs = [of(&[("T-0", 60.0)], 1), of(&[("T-0", 60.0), ("T-1", 110.0)], 2)];
    let apart = FitOptions::default().with(|o| o.set_apart = Some(0.05));
    let fits = fit_failures_in(&logs, None, &apart).unwrap();
    let keys: Vec<&str> = fits.iter().map(|f| f.key.as_str()).collect();
    assert_eq!(keys, ["T", "T/T-0#0", "T/T-0#1", "T/T-1#1"]);
    let rest = &fits[0];
    let all = &fit_failures_in(&logs, None, &FitOptions::default()).unwrap()[0];
    assert_eq!((rest.tools, fits.iter().map(|f| f.failures).sum::<usize>()), (9, all.failures));
    assert!(rest.shape > all.shape && frequent_failers(&fits, 0.05).is_empty());
    for f in &fits[1..] {
        let a = f.apart.as_ref().unwrap();
        assert_eq!((f.tools, f.base_key(), a.key.as_str()), (1, "T", "T"));
        assert_eq!((a.share.failures, f.restoration, f.restoration_ci95), (f.failures, rest.restoration, None));
        assert!(f.scale_h < rest.scale_h && a.share.p < 0.05);
    }
    // the same as naming the keys by hand
    let map = |own: &[&str]| -> BTreeMap<String, String> {
        (0..6).map(|i| format!("T-{i}")).map(|t| (t.clone(), if own.contains(&&*t) { t } else { "T".into() })).collect()
    };
    let by_hand = [logs[0].clone().keyed(map(&["T-0"])), logs[1].clone().keyed(map(&["T-0", "T-1"]))];
    let hand = fit_failures_in(&by_hand, None, &FitOptions::default()).unwrap();
    assert_eq!((hand[0].shape, hand[0].scale_h, hand[0].restoration), (rest.shape, rest.scale_h, rest.restoration));
    // the repairs go with the tools, and what is known of the key holds for them
    let down = down_times_of(&logs, None, &fits).unwrap();
    assert_eq!(down.iter().map(|d| d.key.as_str()).collect::<Vec<_>>(), keys);
    assert_eq!(down.iter().map(|d| d.tools).collect::<Vec<_>>(), [9, 1, 1, 1]);
    let known = apart.clone().with(|o| o.restorations = BTreeMap::from([("T".into(), 0.5)]));
    assert!(fit_failures_in(&logs, None, &known).unwrap().iter().all(|f| f.restoration == Some(0.5)));
    let select = SelectOptions::default().with(|o| {
        o.set_apart = Some(0.05);
        o.restorations.clone_from(&known.restorations);
    });
    let chosen = select_failure_models_in(&logs, None, &select).unwrap();
    assert!(chosen.iter().any(|s| s.fit.key == "T/T-0#0" && s.candidates.len() == 2));
    // nothing to set apart: the fits as they are
    let alike = [of(&[], 5)];
    assert_eq!(
        fit_failures_in(&alike, None, &apart).unwrap(),
        fit_failures_in(&alike, None, &FitOptions::default()).unwrap()
    );
}

#[test]
fn a_tool_that_fails_often_does_not_change_what_pms_restore() {
    // 10 tools of shape 3 whose PMs take half the age, one with a third of the life; the restoration is fitted
    let run = |seed: u64| {
        let names: Vec<String> = (1..10).map(|i| format!("T-{i}")).collect();
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        let mut events = log(&names, 3.0, 300.0, 5.0, 2 * seed);
        events.extend(log(&["T-0"], 3.0, 100.0, 5.0, 2 * seed + 1));
        events.sort_by(|a, b| a.t.total_cmp(&b.t));
        let fit = fit_failures_with(&events, None, &FitOptions::default()).unwrap().remove(0);
        let s = fit.tool_spread.unwrap();
        (fit.restoration.unwrap(), s.restoration, s.shape_ci95)
    };
    let mut all: Vec<_> = std::thread::scope(|s| {
        let run = &run;
        let part = |k: u64| s.spawn(move || (k..40).step_by(8).map(run).collect::<Vec<_>>());
        let parts: Vec<_> = (0..8).map(part).collect();
        parts.into_iter().flat_map(|p| p.join().unwrap()).collect()
    });
    let holds = all.iter().filter(|(_, _, ci)| ci[0] <= 3.0 && 3.0 <= ci[1]).count();
    all.sort_by(|a, b| a.0.total_cmp(&b.0));
    let pooled = all[20].0;
    all.sort_by(|a, b| a.1.total_cmp(&b.1));
    let own = all[20].1;
    println!("restoration {pooled} {own}, intervals {holds}");
    assert!((own - 0.5).abs() < 0.1 && (own - 0.5).abs() < (pooled - 0.5).abs(), "{pooled} {own}");
    assert!(holds >= 33, "{holds}");
}

#[test]
fn new_tools_look_new_and_keys_are_tested_together() {
    // 4 keys a fab, 60 fabs: the test of a key and of a fab, each to say 5 % of them wrongly
    let run = |fab: u64| {
        let names = ["A-1", "A-2", "B-1", "B-2", "C-1", "C-2", "D-1", "D-2"];
        let events = log(&names, 3.0, 100.0, 5.0, fab);
        let fits = fit_failures_with(&events, None, &FitOptions::default()).unwrap();
        let p: Vec<f64> = fits.iter().filter_map(|f| f.start_p).collect();
        let all = combined_start_p(&fits).unwrap();
        assert!(all <= 1.0 && combined_start_p(&fits[..1]).is_none_or(|q| (q - p[0]).abs() < 1e-5));
        (p.len(), p.iter().filter(|&&p| p < 0.05).count(), usize::from(all < 0.05))
    };
    let sums = std::thread::scope(|s| {
        let parts: Vec<_> =
            (0..6).map(|k| s.spawn(move || (0..10).map(|i| run(10 * k + i)).collect::<Vec<_>>())).collect();
        let all: Vec<_> = parts.into_iter().flat_map(|h| h.join().unwrap()).collect();
        all.iter().fold((0, 0, 0), |a, b| (a.0 + b.0, a.1 + b.1, a.2 + b.2))
    });
    println!("{sums:?}");
    assert!(sums.0 > 200 && sums.1 <= 20 && sums.2 <= 7, "{sums:?}");
    assert!(combined_start_p(&[]).is_none());
}

/// `n` failures (Weibull 3 of `scale` hours), of which those past `from` hours of age damage the tool with
/// probability `p`.
fn damaged(n: usize, scale: f64, p: f64, from: f64, r: &mut PyRandom) -> Vec<SimEvent> {
    let mut t = 0.0;
    let mut out = vec![ev("T-1", 0.0, EventKind::ToolState, Some("IDLE"))];
    let sigma = 1.25_f64.ln().sqrt();
    for _ in 0..n {
        let age = r.weibullvariate(scale, 3.0);
        t += age;
        out.push(ev("T-1", t, EventKind::Failure, None));
        let mean: f64 = if age >= from && r.random() < p { 168.0 } else { 3.4 };
        t += r.lognormvariate(mean.ln() - sigma * sigma / 2.0, sigma);
        out.push(ev("T-1", t, EventKind::Repair, None));
    }
    out
}

#[test]
fn logs_with_other_major_failures_do_not_agree() {
    const N: u64 = 60;
    // (scale, probability, start age) of two logs
    let cases = [
        // the same, at random, by wear, and by wear where one log's tools fail younger
        [(100.0, 0.1, 0.0), (100.0, 0.1, 0.0)],
        [(100.0, 0.4, 110.0), (100.0, 0.4, 110.0)],
        [(100.0, 0.4, 70.0), (70.0, 0.4, 70.0)],
        // three times as often; as often, but by wear
        [(100.0, 0.1, 0.0), (100.0, 0.3, 0.0)],
        [(100.0, 0.13, 0.0), (100.0, 0.5, 110.0)],
    ];
    let run = |case: &[(f64, f64, f64); 2]| {
        let mut hits = [0; 2];
        for seed in 0..N {
            let mut r = PyRandom::new(seed);
            let logs = case.map(|(scale, p, from)| damaged(120, scale, p, from, &mut r));
            let g = pooled(&logs, &FitOptions::default()).agreement.unwrap();
            hits[0] += u32::from(g.majors_p.is_some_and(|p| p < 0.05));
            hits[1] += u32::from(g.repairs_p.unwrap() < 0.05);
        }
        hits
    };
    let hits = std::thread::scope(|s| cases.each_ref().map(|c| s.spawn(move || run(c))).map(|h| h.join().unwrap()));
    println!("{hits:?}");
    assert!(hits[..3].iter().all(|h| h[0] <= 8), "{hits:?}");
    assert!(hits[3][0] >= 48 && hits[4][0] >= 55, "{hits:?}");
    // the repair hours alone hardly tell damage at random from damage by wear
    assert!(hits[4][1] <= 15, "{hits:?}");
}

#[test]
fn the_long_repairs_of_each_log_are_counted() {
    let mut r = PyRandom::new(3);
    let logs = [damaged(120, 100.0, 0.0, 0.0, &mut r), damaged(120, 100.0, 0.5, 110.0, &mut r)];
    let long: Vec<usize> = logs
        .iter()
        .map(|l| {
            let at = |k: EventKind| l.iter().filter(move |e| e.kind == k).map(|e| e.t);
            at(EventKind::Failure).zip(at(EventKind::Repair)).filter(|(a, b)| b - a > 24.0 * 60.0).count()
        })
        .collect();
    let f = pooled(&logs, &FitOptions::default());
    let g = f.agreement.unwrap();
    assert_eq!(g.logs.iter().map(|l| l.majors.unwrap()).collect::<Vec<_>>(), long);
    assert!(long[0] == 0 && g.logs[0].youngest_major_h.is_none());
    assert!((110.0..125.0).contains(&g.logs[1].youngest_major_h.unwrap()), "{g:?}");
    assert!(g.majors_p.unwrap() < 0.01, "{g:?}");
    // one kind of repair: nothing to compare
    let none = [damaged(60, 100.0, 0.0, 0.0, &mut r), damaged(60, 100.0, 0.0, 0.0, &mut r)];
    let g = pooled(&none, &FitOptions::default()).agreement.unwrap();
    assert!(g.majors_p.is_none() && g.logs.iter().all(|l| l.majors.is_none()));
}
