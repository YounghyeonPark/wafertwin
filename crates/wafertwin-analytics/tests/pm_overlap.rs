//! `pm_overlaps`: whether a key's tools do their PMs at the same time.

use std::collections::BTreeMap;

use wafertwin_analytics::{FailureLog, PmOverlap, pm_overlaps, pm_overlaps_in};
use wafertwin_core::{EventKind, SimEvent};
use wafertwin_numeric::PyRandom;

fn state(t_h: f64, tool: &str, state: &str) -> SimEvent {
    SimEvent::new(t_h * 60.0, EventKind::ToolState).with(|e| {
        e.tool_id = Some(tool.into());
        e.state = Some(state.into());
    })
}

/// Tools `{key}-{k}` up from 0 to `end` h, with PMs of `long` h at `starts(k)`.
fn line(key: &str, tools: usize, end: f64, long: f64, mut starts: impl FnMut(usize) -> Vec<f64>) -> Vec<SimEvent> {
    let mut out = Vec::new();
    for k in 0..tools {
        let id = format!("{key}-{k}");
        out.push(state(0.0, &id, "IDLE"));
        for t in starts(k) {
            out.extend([state(t, &id, "PM"), state(t + long, &id, "IDLE")]);
        }
        out.push(state(end, &id, "PROD"));
    }
    out.sort_by(|a, b| a.t.total_cmp(&b.t));
    out
}

fn one(events: &[SimEvent]) -> PmOverlap {
    let mut all = pm_overlaps(events, None).unwrap();
    assert_eq!(all.len(), 1);
    all.remove(0)
}

fn weekly(first: f64) -> Vec<f64> {
    (0..10).map(|i| first + 168.0 * f64::from(i)).collect()
}

#[test]
fn pms_due_together_are_told_from_spread_ones() {
    let same = one(&line("T", 4, 1700.0, 6.0, |_| weekly(100.0)));
    assert_eq!((same.tools, same.pms, same.most, same.together), (4, 40, 4, 1.0));
    assert!((same.expected - 60.0 / 1700.0).abs() < 1e-3, "{same:?}");
    assert!(same.is_clustered());
    // each starting an hour after the one before: pairs 1, 2, 3 apart share 5, 4, 3 of 6 h
    let late = one(&line("T", 4, 1700.0, 6.0, |k| weekly(100.0 + k as f64)));
    assert!((late.together - (3.0 * 5.0 + 2.0 * 4.0 + 3.0) / (6.0 * 6.0)).abs() < 1e-3, "{late:?}");
    assert!(late.is_clustered());
    // one after another: no overlap, no test, though one ends as the next starts
    let spread = one(&line("T", 4, 1700.0, 6.0, |k| weekly(100.0 + 6.0 * k as f64)));
    assert_eq!((spread.most, spread.together, spread.p), (1, 0.0, None));
    assert!(!spread.is_clustered());
}

#[test]
fn pms_at_times_of_their_own_are_rarely_named() {
    let mut random = PyRandom::new(1);
    let mut free = 0;
    for run in 0..400 {
        // long PMs in small groups, so that chance overlaps are common
        let events = line("T", 2 + run % 3, 400.0, 10.0, |_| vec![390.0 * random.random()]);
        free += usize::from(one(&events).is_clustered());
    }
    assert!(free <= 10, "{free} of 400");
}

#[test]
fn only_tools_of_one_log_meet_and_only_pms_count() {
    let a = line("T", 1, 1700.0, 6.0, |_| weekly(100.0));
    let logs = [FailureLog::of(&a), FailureLog::of(&a)];
    // a single tool in each log has no fellows
    let apart = pm_overlaps_in(&logs, None).unwrap();
    assert!(apart.is_empty(), "{apart:?}");
    let pair = line("T", 2, 1700.0, 6.0, |_| weekly(100.0));
    let both = pm_overlaps_in(&[FailureLog::of(&pair), FailureLog::of(&pair)], None).unwrap();
    assert_eq!((both[0].tools, both[0].most, both[0].together), (4, 2, 1.0));
    // maintenances after condition alarms are left out; a PM running at the end counts
    let mut events = line("T", 2, 200.0, 6.0, |_| Vec::new());
    for id in ["T-0", "T-1"] {
        let alarm = SimEvent::new(50.0 * 60.0, EventKind::PredictiveMaintenance).with(|e| e.tool_id = Some(id.into()));
        events.extend([alarm, state(50.0, id, "PM"), state(54.0, id, "IDLE"), state(190.0, id, "PM")]);
    }
    events.sort_by(|a, b| a.t.total_cmp(&b.t));
    let end = events.iter().position(|e| e.t == 200.0 * 60.0).unwrap();
    events.truncate(end);
    events.push(state(200.0, "U-1", "IDLE"));
    let seen = one(&events);
    assert_eq!((seen.key.as_str(), seen.pms, seen.most, seen.together), ("T", 2, 2, 1.0));
    let map = BTreeMap::from([("T-0".to_string(), "X".to_string())]);
    assert!(pm_overlaps(&events, Some(&map)).is_err(), "T-1 is not mapped");
}
