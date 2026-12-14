//! Rework and critical queue time counts on a hand-made event stream.

use wafertwin_analytics::{compute, to_json};
use wafertwin_core::{EventKind, SimEvent};

fn at(t: f64, kind: EventKind, tool: &str) -> SimEvent {
    {
        let mut v = SimEvent::new(t, kind);
        v.tool_id = Some(tool.into());
        v.lot_id = Some("P-L00000".into());
        v
    }
}

fn state(t: f64, tool: &str, s: &str) -> SimEvent {
    {
        let mut v = at(t, EventKind::ToolState, tool);
        v.state = Some(s.into());
        v
    }
}

#[test]
fn reworks_and_violations_count_per_group_and_in_all() {
    let events = vec![
        state(0.0, "M-01", "IDLE"),
        state(0.0, "B-01", "IDLE"),
        state(0.0, "B-02", "IDLE"),
        at(5.0, EventKind::Rework, "M-01"),
        at(9.0, EventKind::Rework, "M-01"),
        at(12.0, EventKind::QueueTimeViolation, "B-02"),
        state(20.0, "B-01", "IDLE"),
    ];
    let k = compute(&events, None).unwrap();
    assert_eq!((k.reworks, k.queue_time_violations), (Some(2), Some(1)));
    let by: Vec<_> = k.groups.iter().map(|g| (g.tool_group.as_str(), g.reworks, g.queue_time_violations)).collect();
    assert_eq!(by, [("B", None, Some(1)), ("M", Some(2), None)]);
    let json = to_json(&k);
    assert_eq!(json.matches("\"reworks\"").count(), 2, "{json}");
}

#[test]
fn no_keys_without_rework_or_violations() {
    let k = compute(&[state(0.0, "M-01", "IDLE"), state(9.0, "M-01", "PROD")], None).unwrap();
    assert_eq!((k.reworks, k.queue_time_violations), (None, None));
    let json = to_json(&k);
    assert!(!json.contains("rework") && !json.contains("queue_time"), "{json}");
}

#[test]
fn maintenances_after_false_alarms_are_counted_apart() {
    let alarm = |t: f64, tool: &str, value: Option<f64>| {
        let mut v = at(t, EventKind::ConditionAlarm, tool);
        v.value = value;
        v
    };
    let events = vec![
        state(0.0, "E-01", "IDLE"),
        state(0.0, "E-02", "IDLE"),
        alarm(1.0, "E-01", Some(240.0)),
        at(1.0, EventKind::PredictiveMaintenance, "E-01"),
        alarm(5.0, "E-01", None),
        at(6.0, EventKind::PredictiveMaintenance, "E-01"),
        alarm(7.0, "E-02", None),
        alarm(8.0, "E-02", Some(30.0)), // a real one after the false one: it counts
        at(8.0, EventKind::PredictiveMaintenance, "E-02"),
        state(20.0, "E-01", "IDLE"),
    ];
    let k = compute(&events, None).unwrap();
    let g = &k.groups[0];
    assert_eq!(
        (g.condition_alarms, g.predictive_maintenances, g.false_alarm_maintenances),
        (Some(4), Some(3), Some(1))
    );
    assert!(to_json(&k).contains("\"false_alarm_maintenances\": 1"));
}
