//! A sensor linked to the process drift (`ProcessDrift::sensor`): it ages
//! with the drift, and `drift_apc_shares` turns its run-to-run control into
//! the simulator's `ProcessDrift::apc`.

use std::collections::BTreeMap;

use serde_json::{Value, json};
use wafertwin_core::{EquipmentType, EventKind, SensorReading, SimEvent, Validate, from_value};
use wafertwin_sensors::{Context, Sampling, SensorError, SensorIndex, drift_apc_shares, readings, sensors_for};

fn state(t: f64, s: &str) -> SimEvent {
    let mut e = SimEvent::new(t, EventKind::ToolState);
    e.tool_id = Some("E-01".into());
    e.state = Some(s.into());
    e
}

/// Two weeks of one-hour jobs every two hours; a PM on day 7, a failure on day 10.
fn jobs() -> Vec<SimEvent> {
    let mut events = vec![state(0.0, "IDLE")];
    let mut t: f64 = 60.0;
    while t < 14.0 * 1440.0 {
        let slot = |day: f64| t >= day * 1440.0 && t < day * 1440.0 + 120.0;
        if slot(7.0) {
            events.push(state(t, "PM"));
            events.push(state(t + 60.0, "IDLE"));
        } else if slot(10.0) {
            // the failure cuts a job short
            let mut e = SimEvent::new(t, EventKind::TrackIn);
            e.tool_id = Some("E-01".into());
            e.step_id = Some("s".into());
            events.push(e);
            events.push(state(t, "PROD"));
            let mut e = SimEvent::new(t + 30.0, EventKind::Failure);
            e.tool_id = Some("E-01".into());
            events.push(e);
            events.push(state(t + 30.0, "DOWN"));
            let mut e = SimEvent::new(t + 90.0, EventKind::Repair);
            e.tool_id = Some("E-01".into());
            events.push(e);
            events.push(state(t + 90.0, "IDLE"));
        } else {
            let mut e = SimEvent::new(t, EventKind::TrackIn);
            e.tool_id = Some("E-01".into());
            e.step_id = Some("s".into());
            events.push(e);
            events.push(state(t, "PROD"));
            events.push(state(t + 60.0, "IDLE"));
        }
        t += 120.0;
    }
    events.push(state(14.0 * 1440.0, "IDLE"));
    events
}

fn equipment(sensor: Value, drift: Value) -> EquipmentType {
    let mut x = json!({"id": "x", "name": "x", "unit": "u", "level": {"IDLE": 100.0, "PROD": 100.0, "PM": 0.0}});
    x.as_object_mut().unwrap().extend(sensor.as_object().unwrap().clone());
    from_value(json!({"id": "E", "name": "E", "footprint_m": [1.0, 1.0], "sensors": [x], "drift": drift})).unwrap()
}

fn tools(eq: &EquipmentType) -> BTreeMap<String, &EquipmentType> {
    [("E-01".to_string(), eq)].into()
}

fn rows(eq: &EquipmentType, events: &[SimEvent]) -> Vec<SensorReading> {
    let mut sampling = Sampling::default();
    sampling.period_min = 5.0;
    readings(events, &tools(eq), &sampling, &Context::default()).unwrap().0
}

#[test]
fn a_linked_sensor_ages_with_the_drift() {
    // 2 % a day x 150 per unit of rework probability = 3 a day
    let linked = equipment(json!({}), json!({"rework_per_day": 0.02, "sensor": "x", "sensor_change": 150.0}));
    let specs = sensors_for(Some(&linked)).unwrap();
    assert!((specs[0].aging_per_day - 3.0).abs() < 1e-12);
    // the same readings as the ageing given by hand
    let by_hand = equipment(json!({"aging_per_day": 0.02 * 150.0}), json!({"rework_per_day": 0.02}));
    let events = jobs();
    assert_eq!(rows(&linked, &events), rows(&by_hand, &events));
    // a template sensor links too
    let furnace: EquipmentType = from_value(json!({"id": "F", "name": "F", "footprint_m": [1.0, 1.0],
        "sensor_template": "furnace", "drift": {"rework_per_day": 0.01, "sensor": "tube_temp", "sensor_change": -20.0}}))
    .unwrap();
    let tube = sensors_for(Some(&furnace)).unwrap().into_iter().find(|s| s.id == "tube_temp").unwrap();
    assert!((tube.aging_per_day + 0.2).abs() < 1e-12);
}

#[test]
fn a_drift_sensor_must_exist_and_not_age_on_its_own() {
    let missing = equipment(json!({}), json!({"rework_per_day": 0.02, "sensor": "y", "sensor_change": 1.0}));
    assert!(matches!(sensors_for(Some(&missing)), Err(SensorError::DriftSensor { .. })));
    // an own ageing is refused when the type is checked
    let doubled: Result<EquipmentType, _> = from_value(json!({"id": "E", "name": "E", "footprint_m": [1.0, 1.0],
        "sensors": [{"id": "x", "name": "x", "unit": "u", "level": {"IDLE": 1.0}, "aging_per_day": 1.0}],
        "drift": {"rework_per_day": 0.02, "sensor": "x", "sensor_change": 1.0}}));
    assert!(doubled.unwrap_err().to_string().contains("aging_per_day"));
    // sensor and change go together; the change is not 0
    for drift in [json!({"rework_per_day": 0.02, "sensor": "x"}), json!({"rework_per_day": 0.02, "sensor_change": 1.0})]
    {
        let d: Result<wafertwin_core::ProcessDrift, _> = from_value(drift);
        assert!(d.unwrap_err().to_string().contains("sensor_change"));
    }
    let mut d = wafertwin_core::ProcessDrift::new(0.02).with_sensor("x", 0.0);
    assert!(d.validate().is_err());
    d = d.with_sensor("x", 2.0);
    assert!(d.validate().is_ok());
    assert_eq!(d.sensor_aging_per_day(), Some(0.04));
}

/// 1 - corrected / uncorrected ageing over the readings in PROD.
fn measured(apc: Value, events: &[SimEvent]) -> f64 {
    let drift = json!({"rework_per_day": 0.02, "sensor": "x", "sensor_change": 150.0});
    let plain = rows(&equipment(json!({}), drift.clone()), events);
    let ctl = rows(&equipment(json!({"apc": apc}), drift), events);
    let sum = |r: &[SensorReading]| r.iter().filter(|r| r.state == "PROD").map(|r| r.value - 100.0).sum::<f64>();
    1.0 - sum(&ctl) / sum(&plain)
}

#[test]
fn the_apc_share_matches_the_corrected_readings() {
    let events = jobs();
    for apc in [
        json!({"weight": 0.05}),
        json!({"weight": 0.3}),
        json!({"weight": 1.0}),
        json!({"weight": 0.3, "max_correction": 4.0}),
    ] {
        let drift = json!({"rework_per_day": 0.02, "sensor": "x", "sensor_change": 150.0});
        let eq = equipment(json!({"apc": apc}), drift);
        let shares = drift_apc_shares(&SensorIndex::of(&events, &tools(&eq)), &tools(&eq)).unwrap();
        assert_eq!(shares.len(), 1);
        let s = &shares[0];
        assert_eq!((s.equipment_type.as_str(), s.sensor.as_str(), s.tools), ("E", "x", 1));
        // 14 days of a job every 2 h, less the PM slot (the failed job counts)
        assert_eq!(s.jobs, 167);
        let (share, seen) = (s.share.unwrap(), measured(apc.clone(), &events));
        assert!((share - seen).abs() < 0.01, "{apc}: {share} vs {seen}");
        // an EWMA trails a ramp by one job gap / weight: here 2 h / w
        if apc.get("max_correction").is_none() {
            let (lag, want) = (s.lag_days.unwrap(), 2.0 / 24.0 / apc["weight"].as_f64().unwrap());
            assert!((lag / want - 1.0).abs() < 0.2, "{apc}: lag {lag} vs {want}");
        }
    }
    // weight 1: each job is corrected by the last one's ageing, 2 h behind
    let eq = equipment(
        json!({"apc": {"weight": 1.0}}),
        json!({"rework_per_day": 0.02, "sensor": "x", "sensor_change": 150.0}),
    );
    let share = drift_apc_shares(&SensorIndex::of(&events, &tools(&eq)), &tools(&eq)).unwrap()[0].share.unwrap();
    assert!(share > 0.95, "{share}");
}

#[test]
fn types_without_a_controlled_drift_sensor_have_no_share() {
    let events = jobs();
    let plain = equipment(json!({"aging_per_day": 1.0, "apc": {"weight": 0.3}}), json!({"rework_per_day": 0.02}));
    let unlinked = drift_apc_shares(&SensorIndex::of(&events, &tools(&plain)), &tools(&plain)).unwrap();
    assert!(unlinked.is_empty());
    let uncontrolled = equipment(json!({}), json!({"rework_per_day": 0.02, "sensor": "x", "sensor_change": 1.0}));
    assert!(
        drift_apc_shares(&SensorIndex::of(&events, &tools(&uncontrolled)), &tools(&uncontrolled)).unwrap().is_empty()
    );
}
