//! Condition monitoring and maintenance policies (ADR 0007).

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::{Value, json};
use wafertwin_core::plugins::{AlarmContext, MaintenanceAction, MaintenancePolicy};
use wafertwin_core::{EquipmentType, EventKind, Layout, ProductSpec, Registry, Route, Scenario, SimEvent, from_value};
use wafertwin_sim::{SimError, SimInput, run};

const MONTH_MIN: f64 = 30.0 * 24.0 * 60.0;
const HORIZON_MIN: f64 = 24.0 * 60.0 * 60.0;

/// One product, a lot every 40 min, on step F (group F, 2 tools, 30 min,
/// MTBF 20 h, MTTR 4 h) for 60 days.
fn simulate(monitoring: Option<Value>, policy: Option<&str>) -> Result<Vec<SimEvent>, SimError> {
    let products: Vec<ProductSpec> = vec![
        from_value(json!({"id": "P", "name": "P", "route_id": "R", "wafer_starts_per_month": 25.0 * MONTH_MIN / 40.0}))
            .unwrap(),
    ];
    let route: Route = from_value(
        json!({"id": "R", "steps": [{"id": "F", "name": "F", "tool_group": "F", "process_time_min": 30.0}]}),
    )
    .unwrap();
    let routes: BTreeMap<String, Route> = [("R".to_string(), route)].into();
    let mut eq = json!({"id": "F", "name": "F", "footprint_m": [2.0, 2.0], "mtbf_h": 20.0, "mttr_h": 4.0});
    if let Some(m) = monitoring {
        eq["monitoring"] = m;
    }
    let equipment: BTreeMap<String, EquipmentType> = [("F".to_string(), from_value(eq).unwrap())].into();
    let groups = vec![from_value(json!({"id": "F", "equipment_type": "F", "count": 2})).unwrap()];
    let layout = {
        let mut v = Layout::default();
        v.id = "l".into();
        v.site_id = "s".into();
        v.bays = vec![];
        v.placements = vec![];
        v.issues = vec![];
        v
    };
    let scenario = {
        let mut v = Scenario::new("condition");
        v.horizon_h = HORIZON_MIN / 60.0;
        v.transport_min = Some(1.0);
        v.maintenance_policy = policy.map(str::to_owned);
        v
    };
    let mut registry = Registry::new();
    wafertwin_sim::register(&mut registry);
    registry.maintenance_policies.register("give-up", |_| Ok(Box::new(GiveUp(AtomicUsize::new(0)))));
    let recipes = BTreeMap::new();
    let input = {
        let mut v = SimInput::new(&products, &routes, &groups, &layout, &scenario, &equipment);
        v.recipes = &recipes;
        v
    };
    run(input, &registry)
}

fn monitoring(recall: f64) -> Option<Value> {
    Some(json!({"lead_h": 2.0, "recall": recall, "maintenance_h": 1.0}))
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

/// Mean release-to-ship minutes.
fn cycle_time(events: &[SimEvent]) -> f64 {
    let release: BTreeMap<&str, f64> =
        of(events, EventKind::LotRelease).iter().map(|e| (e.lot_id.as_deref().unwrap(), e.t)).collect();
    let cts: Vec<f64> =
        of(events, EventKind::LotShip).iter().map(|e| e.t - release[e.lot_id.as_deref().unwrap()]).collect();
    cts.iter().sum::<f64>() / cts.len() as f64
}

#[test]
fn alarms_alone_change_nothing_else() {
    let plain = simulate(None, None).unwrap();
    let watched = simulate(monitoring(1.0), None).unwrap();
    let rest: Vec<&SimEvent> = watched.iter().filter(|e| e.kind != EventKind::ConditionAlarm).collect();
    assert_eq!(rest, plain.iter().collect::<Vec<_>>());

    // every failure gets its alarm 2 h ahead, or at once when it comes sooner
    let failures = of(&plain, EventKind::Failure);
    let alarms = of(&watched, EventKind::ConditionAlarm);
    assert!(failures.len() > 100, "{}", failures.len());
    for a in &alarms {
        let ahead = a.value.unwrap();
        assert!(ahead > 0.0 && ahead <= 120.0, "{ahead}");
        let at = a.t + ahead;
        // the failure follows, unless it lies past the horizon or waits for... nothing else here
        assert!(
            at > HORIZON_MIN || failures.iter().any(|f| f.tool_id == a.tool_id && f.t == at),
            "alarm at {} without its failure at {at}",
            a.t
        );
    }
    let past_horizon = alarms.iter().filter(|a| a.t + a.value.unwrap() > HORIZON_MIN).count();
    assert_eq!(alarms.len() - past_horizon, failures.len());
    assert!(alarms.iter().filter(|a| a.value == Some(120.0)).count() > alarms.len() * 8 / 10);
}

#[test]
fn recall_detects_a_share_of_the_failures() {
    let events = simulate(monitoring(0.5), None).unwrap();
    let (alarms, failures) = (of(&events, EventKind::ConditionAlarm).len(), of(&events, EventKind::Failure).len());
    let share = alarms as f64 / failures as f64;
    assert!((0.35..0.65).contains(&share), "{alarms} alarms for {failures} failures");
    assert!(simulate(monitoring(0.0), None).unwrap().iter().all(|e| e.kind != EventKind::ConditionAlarm));
}

#[test]
fn the_predictive_policy_averts_failures() {
    let reactive = simulate(monitoring(1.0), None).unwrap();
    let events = simulate(monitoring(1.0), Some("predictive")).unwrap();
    let alarms = of(&events, EventKind::ConditionAlarm);
    let maintenances = of(&events, EventKind::PredictiveMaintenance);
    let failures = of(&events, EventKind::Failure);
    // each alarm ends in a maintenance or, when the failure comes first, a failure
    let open = alarms.len() - maintenances.len() - failures.len();
    assert!(open <= 2, "{} alarms, {} maintenances, {} failures", alarms.len(), maintenances.len(), failures.len());
    assert!(failures.len() * 20 < maintenances.len(), "{} failures", failures.len());
    for m in &maintenances {
        // after the current 30-min job at most, and before the failure it averts
        let alarm = alarms.iter().rev().find(|a| a.tool_id == m.tool_id && a.t <= m.t).unwrap();
        assert!(m.t - alarm.t <= 30.0 + 1e-9, "{} after the alarm", m.t - alarm.t);
        assert!(m.value.unwrap() > 0.0);
        // state PM for maintenance_h, no failure meanwhile
        let same_tool = |e: &&SimEvent| e.kind == EventKind::ToolState && e.tool_id == m.tool_id;
        let pm = events.iter().filter(same_tool).rfind(|e| e.t == m.t); // an IDLE may come first at the same time
        assert_eq!(pm.unwrap().state.as_deref(), Some("PM"));
        let next = events.iter().filter(same_tool).find(|e| e.t > m.t);
        assert!(next.is_none_or(|e| e.t >= m.t + 60.0 - 1e-9 && e.state.as_deref() != Some("DOWN")));
    }
    // 1 h maintenances instead of 4 h repairs: far less time down, shorter cycle times
    let (down, down_reactive) = (unavailable_min(&events), unavailable_min(&reactive));
    assert!(down * 2.5 < down_reactive, "{down} vs {down_reactive} min DOWN or PM");
    assert!(cycle_time(&events) < cycle_time(&reactive));
}

#[test]
fn the_predictive_now_policy_maintains_at_the_alarm() {
    let events = simulate(monitoring(1.0), Some("predictive-now")).unwrap();
    let alarms = of(&events, EventKind::ConditionAlarm);
    let maintenances = of(&events, EventKind::PredictiveMaintenance);
    assert!(of(&events, EventKind::Failure).is_empty());
    assert_eq!(alarms.len(), maintenances.len());
    for (a, m) in alarms.iter().zip(&maintenances) {
        assert_eq!((a.t, &a.tool_id), (m.t, &m.tool_id));
    }
    // a job the maintenance paused ends after it: no job is shorter than 30 min, some run 90
    let mut start: BTreeMap<String, f64> = BTreeMap::new();
    let mut lengths = Vec::new();
    for e in &events {
        let lot = e.lot_id.as_deref().unwrap_or_default().to_string();
        match e.kind {
            EventKind::TrackIn => {
                start.insert(lot, e.t);
            }
            EventKind::TrackOut => lengths.push(e.t - start[&lot]),
            _ => {}
        }
    }
    assert!(lengths.iter().all(|&l| l >= 30.0 - 1e-9));
    assert!(lengths.iter().any(|&l| (l - 90.0).abs() < 1e-6));
}

/// Fails at its second alarm.
struct GiveUp(AtomicUsize);

impl MaintenancePolicy for GiveUp {
    fn on_alarm(&self, _alarm: &AlarmContext<'_>) -> MaintenanceAction {
        self.0.fetch_add(1, Ordering::SeqCst);
        MaintenanceAction::AfterJob
    }

    fn failed(&self) -> bool {
        self.0.load(Ordering::SeqCst) >= 2
    }
}

#[test]
fn a_failed_policy_stops_the_run() {
    let alarms = simulate(monitoring(1.0), None).unwrap();
    let second = of(&alarms, EventKind::ConditionAlarm)[1].t;
    let err = simulate(monitoring(1.0), Some("give-up")).unwrap_err();
    assert_eq!(err, SimError::PolicyFailed { policy: "give-up".into(), t_min: second });
}

#[test]
fn an_unknown_policy_is_an_error() {
    let err = simulate(monitoring(1.0), Some("psychic")).unwrap_err();
    assert!(err.to_string().contains("psychic"), "{err}");
}

#[test]
fn false_alarms_come_while_the_tool_is_up() {
    let noisy = || Some(json!({"lead_h": 2.0, "maintenance_h": 1.0, "false_alarms_per_week": 7.0}));
    let plain = simulate(monitoring(1.0), None).unwrap();
    let events = simulate(noisy(), None).unwrap();
    // recorded only: everything else as before
    let real = |e: &&SimEvent| e.kind != EventKind::ConditionAlarm || e.value.is_some();
    assert_eq!(events.iter().filter(real).collect::<Vec<_>>(), plain.iter().collect::<Vec<_>>());
    let false_alarms: Vec<&SimEvent> =
        events.iter().filter(|e| e.kind == EventKind::ConditionAlarm && e.value.is_none()).collect();
    // one a day per tool, less the time down: 2 tools x 60 days
    assert!((80..=140).contains(&false_alarms.len()), "{}", false_alarms.len());
    for a in &false_alarms {
        let state =
            events.iter().rfind(|e| e.kind == EventKind::ToolState && e.tool_id == a.tool_id && e.t <= a.t).unwrap();
        assert!(
            !matches!(state.state.as_deref(), Some("DOWN" | "PM")),
            "false alarm at {} while {:?}",
            a.t,
            state.state
        );
    }

    // a policy acts on every alarm: more maintenances than with true alarms only
    let acting = simulate(noisy(), Some("predictive")).unwrap();
    let truthful = simulate(monitoring(1.0), Some("predictive")).unwrap();
    let n = |ev: &[SimEvent]| of(ev, EventKind::PredictiveMaintenance).len();
    assert!(n(&acting) > n(&truthful) + 50, "{} vs {}", n(&acting), n(&truthful));
    assert!(unavailable_min(&acting) > unavailable_min(&truthful));
}
