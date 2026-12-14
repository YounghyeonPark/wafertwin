//! Maintenance policies with context: the next PM, the group's tools up,
//! asking again later (ADR 0007).

use std::collections::BTreeMap;
use std::sync::Mutex;

use serde_json::{Value, json};
use wafertwin_core::plugins::{AlarmContext, MaintenanceAction, MaintenancePolicy};
use wafertwin_core::{EquipmentType, EventKind, Layout, ProductSpec, Registry, Route, Scenario, SimEvent, from_value};
use wafertwin_sim::{SimInput, run};

const MONTH_MIN: f64 = 30.0 * 24.0 * 60.0;
const HORIZON_MIN: f64 = 60.0 * 24.0 * 60.0;
const PM_EVERY_MIN: f64 = 8.0 * 60.0;

/// What [`Record`] saw: tool, tools, tools up, minutes to the PM, lead, age.
type Seen = (String, usize, usize, Option<f64>, f64, f64);

/// Defers each alarm once by 10 min, then maintains after the job; records the contexts.
struct Record(Mutex<Vec<Seen>>);

impl MaintenancePolicy for Record {
    fn on_alarm(&self, a: &AlarmContext<'_>) -> MaintenanceAction {
        let seen = (a.tool_id.to_string(), a.tools, a.tools_up, a.pm_in_min, a.lead_h, a.alarm_age_min);
        self.0.lock().unwrap().push(seen);
        if a.alarm_age_min == 0.0 { MaintenanceAction::Defer(10.0) } else { MaintenanceAction::AfterJob }
    }
}

/// One product, a lot every 40 min, on group F (2 tools, 30 min, MTBF 20 h,
/// MTTR 4 h, alarms 2 h ahead, 1 h maintenance, a 1 h PM every 8 h with `pm`)
/// for 60 days.
fn simulate(pm: bool, policy: Option<&str>) -> Vec<SimEvent> {
    simulate_seen(pm, policy).0
}

/// [`simulate`] and what the `record` policy saw.
fn simulate_seen(pm: bool, policy: Option<&str>) -> (Vec<SimEvent>, Vec<Seen>) {
    let products: Vec<ProductSpec> = vec![
        from_value(json!({"id": "P", "name": "P", "route_id": "R", "wafer_starts_per_month": 25.0 * MONTH_MIN / 40.0}))
            .unwrap(),
    ];
    let route: Route = from_value(
        json!({"id": "R", "steps": [{"id": "F", "name": "F", "tool_group": "F", "process_time_min": 30.0}]}),
    )
    .unwrap();
    let routes: BTreeMap<String, Route> = [("R".to_string(), route)].into();
    let mut eq: Value = json!({"id": "F", "name": "F", "footprint_m": [2.0, 2.0], "mtbf_h": 20.0, "mttr_h": 4.0,
        "monitoring": {"lead_h": 2.0, "maintenance_h": 1.0}});
    if pm {
        eq["pm"] = json!([{"name": "weekly", "every_h": 8.0, "duration_h": 1.0}]);
    }
    let equipment: BTreeMap<String, EquipmentType> = [("F".to_string(), from_value(eq).unwrap())].into();
    let groups = vec![from_value(json!({"id": "F", "equipment_type": "F", "count": 2})).unwrap()];
    let layout = {
        let mut v = Layout::default();
        v.id = "l".into();
        v.site_id = "s".into();
        v
    };
    let scenario = {
        let mut v = Scenario::new("context");
        v.horizon_h = HORIZON_MIN / 60.0;
        v.transport_min = Some(1.0);
        v.maintenance_policy = policy.map(str::to_owned);
        v
    };
    let mut registry = Registry::new();
    wafertwin_sim::register(&mut registry);
    let record = std::sync::Arc::new(Record(Mutex::new(Vec::new())));
    let shared = record.clone();
    registry.maintenance_policies.register("record", move |_| Ok(Box::new(Shared(shared.clone()))));
    let recipes = BTreeMap::new();
    let input = {
        let mut v = SimInput::new(&products, &routes, &groups, &layout, &scenario, &equipment);
        v.recipes = &recipes;
        v
    };
    let events = run(input, &registry).unwrap();
    let seen = record.0.lock().unwrap().clone();
    (events, seen)
}

struct Shared(std::sync::Arc<Record>);

impl MaintenancePolicy for Shared {
    fn on_alarm(&self, a: &AlarmContext<'_>) -> MaintenanceAction {
        self.0.on_alarm(a)
    }
}

fn of(events: &[SimEvent], kind: EventKind) -> Vec<&SimEvent> {
    events.iter().filter(|e| e.kind == kind).collect()
}

/// Tool minutes in DOWN or PM.
fn unavailable_min(events: &[SimEvent]) -> f64 {
    let mut since: BTreeMap<&str, (f64, bool)> = BTreeMap::new();
    let mut total = 0.0;
    for e in of(events, EventKind::ToolState) {
        let tool = e.tool_id.as_deref().unwrap();
        if let Some((t0, true)) = since.get(tool) {
            total += e.t - t0;
        }
        since.insert(tool, (e.t, matches!(e.state.as_deref(), Some("DOWN" | "PM"))));
    }
    total + since.values().filter(|s| s.1).map(|s| HORIZON_MIN - s.0).sum::<f64>()
}

#[test]
fn a_maintenance_rides_along_with_a_pm_that_comes_within_the_lead() {
    let alone = simulate(true, Some("predictive"));
    let events = simulate(true, Some("predictive-pm"));
    let maintenances = of(&events, EventKind::PredictiveMaintenance);
    // some run in a PM: at a PM's due time (or after the job then running)
    let in_pm = maintenances.iter().filter(|m| m.t % PM_EVERY_MIN <= 30.0 + 1e-9).count();
    let in_pm_alone =
        of(&alone, EventKind::PredictiveMaintenance).iter().filter(|m| m.t % PM_EVERY_MIN <= 30.0 + 1e-9).count();
    assert!(
        in_pm > maintenances.len() / 4 && in_pm > 3 * in_pm_alone,
        "{in_pm} of {} ({in_pm_alone})",
        maintenances.len()
    );
    for m in &maintenances {
        assert!(m.value.unwrap() > 0.0, "before the failure it averts");
    }
    // one stop instead of two: less time down or in PM, failures still rare
    let failures = of(&events, EventKind::Failure).len();
    assert!(failures * 10 < maintenances.len(), "{failures} failures, {} maintenances", maintenances.len());
    let (down, down_alone) = (unavailable_min(&events), unavailable_min(&alone));
    assert!(down < down_alone - 1000.0, "{down} vs {down_alone} min");
}

#[test]
fn without_a_pm_plan_with_pm_is_after_the_job() {
    let a = simulate(false, Some("predictive"));
    let b = simulate(false, Some("predictive-pm"));
    assert_eq!(a, b);
}

#[test]
fn a_deferred_alarm_is_asked_about_again_with_its_age() {
    let (events, seen) = simulate_seen(true, Some("record"));
    let alarms = of(&events, EventKind::ConditionAlarm);
    assert_eq!(seen.iter().filter(|s| s.5 == 0.0).count(), alarms.len());
    let again: Vec<&Seen> = seen.iter().filter(|s| s.5 > 0.0).collect();
    assert!(again.len() + 5 >= alarms.len(), "{} of {}", again.len(), alarms.len());
    for (tool, tools, up, pm_in, lead, age) in &seen {
        assert!(tool.starts_with('F'));
        assert_eq!((*tools, *lead), (2, 2.0));
        assert!(*up <= 2);
        let pm_in = pm_in.unwrap();
        assert!((0.0..=PM_EVERY_MIN).contains(&pm_in), "{pm_in}");
        assert!(*age == 0.0 || (*age - 10.0).abs() < 1e-9, "{age}");
    }
    // each maintenance at least 10 min after its alarm: after the job or the 1 h PM then running
    for m in of(&events, EventKind::PredictiveMaintenance) {
        let a = alarms.iter().rev().find(|a| a.tool_id == m.tool_id && a.t <= m.t).unwrap();
        assert!((10.0 - 1e-9..=10.0 + 60.0 + 1e-9).contains(&(m.t - a.t)), "{}", m.t - a.t);
    }
}

#[test]
fn the_defer_policy_waits_for_a_lull_up_to_half_the_lead() {
    let events = simulate(true, Some("predictive-defer"));
    let alarms = of(&events, EventKind::ConditionAlarm);
    let maintenances = of(&events, EventKind::PredictiveMaintenance);
    let mut later = 0;
    for m in &maintenances {
        let a = alarms.iter().rev().find(|a| a.tool_id == m.tool_id && a.t <= m.t).unwrap();
        let wait = m.t - a.t;
        // at most half the 2 h lead, plus the job then running
        assert!(wait <= 60.0 + 30.0 + 1e-9, "{wait}");
        later += usize::from(wait > 30.0 + 1e-9);
    }
    assert!(later > 0, "some wait out a busy queue");
    assert!(of(&events, EventKind::Failure).len() * 10 < maintenances.len());
}
