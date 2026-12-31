//! Several logs fitted together (`fit_failures_in`) and whether they agree.

use std::collections::BTreeMap;

use wafertwin_analytics::{
    AnalyticsError, FailureFit, FailureLog, FitOptions, PmClock, SelectOptions, down_times, down_times_in,
    fit_failures_in, fit_failures_with, select_failure_models_in,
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
    assert_eq!(x, y);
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
