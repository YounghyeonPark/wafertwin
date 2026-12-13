//! `merge_alarms` merges in place exactly as a stable sort of events then
//! alarms by time (Python's `sorted(events + alarms)`).

use wafertwin_cli::merge_alarms;
use wafertwin_core::{EventKind, SimEvent};

fn ev(t: f64, kind: EventKind, tag: &str) -> SimEvent {
    let mut e = SimEvent::new(t, kind);
    e.lot_id = Some(tag.into());
    e
}

#[test]
fn alarms_go_after_the_events_of_their_time_in_their_order() {
    let events: Vec<SimEvent> = [0.0, 1.0, 1.0, 2.0, 5.0, 5.0, 9.0]
        .iter()
        .enumerate()
        .map(|(k, &t)| ev(t, EventKind::Queue, &format!("e{k}")))
        .collect();
    let alarms: Vec<SimEvent> = [5.0, -1.0, 1.0, 5.0, 12.0, 1.0, 0.0]
        .iter()
        .enumerate()
        .map(|(k, &t)| ev(t, EventKind::Alarm, &format!("a{k}")))
        .collect();
    let mut want: Vec<SimEvent> = events.iter().chain(&alarms).cloned().collect();
    want.sort_by(|a, b| a.t.total_cmp(&b.t)); // stable
    let tags = |v: &[SimEvent]| v.iter().map(|e| e.lot_id.as_deref().unwrap().to_string()).collect::<Vec<_>>();
    assert_eq!(tags(&merge_alarms(events.clone(), alarms.clone())), tags(&want));
    assert_eq!(merge_alarms(events.clone(), alarms), want);
    assert_eq!(merge_alarms(events.clone(), Vec::new()), events);
    assert_eq!(tags(&merge_alarms(Vec::new(), vec![ev(3.0, EventKind::Alarm, "x")])), ["x"]);
}
