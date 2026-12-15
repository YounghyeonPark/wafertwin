//! Sensor realism for ML: ageing, faults of the sensor itself, and alarm
//! statistics against the failures.

use std::collections::BTreeMap;

use serde_json::{Value, json};
use wafertwin_core::{EquipmentType, EventKind, SensorFaultKind, SimEvent, from_value};
use wafertwin_sensors::{CSV_FIELDS_WITH_FAULT, Context, Sampling, alarm_stats, readings, write_csv_to};

fn state(t: f64, s: &str) -> SimEvent {
    let mut e = SimEvent::new(t, EventKind::ToolState);
    e.tool_id = Some("E-01".into());
    e.state = Some(s.into());
    e
}

fn equipment(sensor: Value) -> EquipmentType {
    let mut x = json!({"id": "x", "name": "x", "unit": "u", "level": {"IDLE": 100.0, "PM": 0.0}});
    x.as_object_mut().unwrap().extend(sensor.as_object().unwrap().clone());
    from_value(json!({"id": "E", "name": "E", "footprint_m": [1.0, 1.0], "sensors": [x]})).unwrap()
}

fn tools(eq: &EquipmentType) -> BTreeMap<String, &EquipmentType> {
    [("E-01".to_string(), eq)].into()
}

#[test]
fn ageing_runs_from_the_last_pm() {
    // 1.44 a day = 0.001 a minute
    let eq = equipment(json!({"aging_per_day": 1.44}));
    let events = vec![state(0.0, "IDLE"), state(1000.0, "PM"), state(1060.0, "IDLE"), state(2000.0, "IDLE")];
    let (rows, _) = readings(
        &events,
        &tools(&eq),
        &{
            let mut v = Sampling::default();
            v.period_min = 10.0;
            v
        },
        &Context::default(),
    )
    .unwrap();
    let at = |t: f64| rows.iter().find(|r| r.t == t).unwrap().value;
    assert!((at(500.0) - 100.5).abs() < 1e-9);
    assert_eq!(at(1030.0), 0.0, "PM: not a drift state");
    assert!((at(1100.0) - 100.04).abs() < 1e-9);
    assert!(rows.iter().all(|r| r.minutes_to_failure.is_none() && r.sensor_fault.is_none()));
}

/// Two weeks idle, sampled each minute.
fn faulty(fault: Value) -> (Vec<wafertwin_core::SensorReading>, Vec<SimEvent>, EquipmentType) {
    let eq = equipment(json!({"noise_std": 1.0, "high_limit": 120.0, "fault": fault}));
    let events = vec![state(0.0, "IDLE"), state(14.0 * 1440.0, "IDLE")];
    let (rows, alarms) = readings(
        &events,
        &tools(&eq),
        &{
            let mut v = Sampling::default();
            v.period_min = 1.0;
            v
        },
        &Context::default(),
    )
    .unwrap();
    (rows, alarms, eq)
}

#[test]
fn offset_faults_shift_readings_and_raise_alarms() {
    let (rows, alarms, eq) = faulty(json!({"per_week": 10.0, "duration_h": 1.0, "kind": "offset", "offset": 50.0}));
    let (bad, good): (Vec<_>, Vec<_>) = rows.iter().partition(|r| r.sensor_fault.is_some());
    // 10 faults of 1 h a week: about 6 % of the time
    let share = bad.len() as f64 / rows.len() as f64;
    assert!((0.03..0.10).contains(&share), "{share}");
    assert!(bad.iter().all(|r| r.sensor_fault == Some(SensorFaultKind::Offset) && r.value > 135.0));
    assert!(good.iter().all(|r| (r.value - 100.0).abs() < 6.0));
    // each fault breaks the limit once; no failure foretold them
    let starts = rows.windows(2).filter(|w| w[0].sensor_fault.is_none() && w[1].sensor_fault.is_some()).count();
    assert_eq!(alarms.len(), starts);
    let stats = &alarm_stats(&[state(0.0, "IDLE"), state(14.0 * 1440.0, "IDLE")], &alarms, &tools(&eq))[0];
    assert_eq!((stats.failures, stats.recall, stats.false_alarms), (0, None, alarms.len()));
    assert!((stats.false_alarms_per_week - alarms.len() as f64 / 2.0).abs() < 1e-3);

    // the CSV gains the label column
    let mut csv = Vec::new();
    let events = vec![state(0.0, "IDLE"), state(14.0 * 1440.0, "IDLE")];
    let sampling = {
        let mut v = Sampling::default();
        v.period_min = 60.0;
        v
    };
    write_csv_to(&mut csv, &events, &tools(&eq), &sampling, &Context::default()).unwrap();
    let text = String::from_utf8(csv).unwrap();
    assert_eq!(text.lines().next().unwrap(), CSV_FIELDS_WITH_FAULT.join(","));
}

#[test]
fn stuck_sensors_hold_their_last_reading() {
    let (rows, _, _) = faulty(json!({"per_week": 10.0, "duration_h": 1.0}));
    let mut faults = 0;
    for w in rows.windows(2) {
        if w[1].sensor_fault == Some(SensorFaultKind::Stuck) {
            assert_eq!(w[1].value, w[0].value, "at {}", w[1].t);
            faults += usize::from(w[0].sensor_fault.is_none());
        }
    }
    assert!(faults > 10, "{faults}");
}

#[test]
fn alarm_stats_measure_recall_lead_and_false_alarms() {
    let eq: EquipmentType =
        from_value(json!({"id": "E", "name": "E", "footprint_m": [1.0, 1.0], "degradation_window_h": 10.0})).unwrap();
    let tool = |mut e: SimEvent| {
        e.tool_id = Some("E-01".into());
        e
    };
    let alarm = |t: f64| tool(SimEvent::new(t, EventKind::Alarm));
    // failures at 20 h and 50 h, a failure averted at 80 h by a maintenance at 75 h; one week in all
    let mut pm = tool(SimEvent::new(75.0 * 60.0, EventKind::PredictiveMaintenance));
    pm.value = Some(5.0 * 60.0);
    let events = vec![
        tool(SimEvent::new(20.0 * 60.0, EventKind::Failure)),
        tool(SimEvent::new(50.0 * 60.0, EventKind::Failure)),
        pm,
        state(7.0 * 1440.0, "IDLE"),
    ];
    // 16 h and 18 h foretell the first (lead 4 h); 72 h the averted one (lead 8 h);
    // 2 h (outside the first window) and 100 h are false; none before the second
    let alarms: Vec<SimEvent> = [2.0, 16.0, 18.0, 72.0, 100.0].iter().map(|h| alarm(h * 60.0)).collect();
    let stats = alarm_stats(&events, &alarms, &[("E-01".to_string(), &eq)].into());
    let s = &stats[0];
    assert_eq!((s.equipment_type.as_str(), s.tools, s.failures, s.detected), ("E", 1, 3, 2));
    assert_eq!((s.recall, s.lead_h, s.false_alarms), (Some(0.667), Some(6.0), 2));
    assert_eq!(s.false_alarms_per_week, 2.0);
}

#[test]
fn noise_bursts_widen_the_readings_and_leave_the_rest_alone() {
    let (plain, _, _) = faulty(json!({"per_week": 10.0, "duration_h": 1.0, "kind": "offset", "offset": 1e-9}));
    let (rows, alarms, _) = faulty(json!({"per_week": 10.0, "duration_h": 1.0, "kind": "noise", "noise_std": 20.0}));
    assert_eq!(rows.len(), plain.len());
    let (bad, good): (Vec<_>, Vec<_>) = rows.iter().partition(|r| r.sensor_fault.is_some());
    assert!(bad.iter().all(|r| r.sensor_fault == Some(SensorFaultKind::Noise)));
    let sd = |xs: &[&wafertwin_core::SensorReading]| {
        let m = xs.iter().map(|r| r.value).sum::<f64>() / xs.len() as f64;
        (xs.iter().map(|r| (r.value - m).powi(2)).sum::<f64>() / xs.len() as f64).sqrt()
    };
    // the bursts' own draws: outside them the readings are the plain ones
    assert!((15.0..25.0).contains(&sd(&bad)), "{}", sd(&bad));
    assert!((0.8..1.2).contains(&sd(&good)), "{}", sd(&good));
    for (r, p) in rows.iter().zip(&plain) {
        if r.sensor_fault.is_none() {
            assert_eq!(r.value, p.value, "at {}", r.t);
        }
    }
    // a burst crosses the 120 limit now and then: false alarms
    assert!(!alarms.is_empty());
}

#[test]
fn dropouts_leave_gaps_without_readings() {
    let (all, _, _) = faulty(json!({"per_week": 10.0, "duration_h": 1.0, "kind": "offset", "offset": 1e-9}));
    let (rows, alarms, _) = faulty(json!({"per_week": 10.0, "duration_h": 1.0, "kind": "dropout"}));
    let missing = all.len() - rows.len();
    let share = missing as f64 / all.len() as f64;
    assert!((0.03..0.10).contains(&share), "{share}");
    assert!(rows.iter().all(|r| r.sensor_fault.is_none()));
    let gaps = rows.windows(2).filter(|w| w[1].t - w[0].t > 1.5).count();
    assert!(gaps > 10, "{gaps}");
    assert!(alarms.is_empty());
}

#[test]
fn a_noise_fault_needs_its_noise() {
    let fault: Result<wafertwin_core::SensorFault, _> =
        wafertwin_core::from_value(json!({"per_week": 1.0, "duration_h": 1.0, "kind": "noise"}));
    assert!(fault.unwrap_err().to_string().contains("noise_std"));
}

/// Sensors `a`, `b` (a common cause "daq") and `c` (its own faults), two weeks idle at 1 min.
fn common_cause(c_common: Option<&str>) -> Vec<wafertwin_core::SensorReading> {
    let sensor = |id: &str, fault: Value| json!({"id": id, "name": id, "unit": "u", "level": {"IDLE": 100.0}, "noise_std": 1.0, "fault": fault});
    let mut c = json!({"per_week": 5.0, "duration_h": 2.0, "kind": "offset", "offset": 3.0});
    if let Some(name) = c_common {
        c["common"] = json!(name);
    }
    let eq: EquipmentType = from_value(json!({"id": "E", "name": "E", "footprint_m": [1.0, 1.0], "sensors": [
        sensor("a", json!({"per_week": 5.0, "duration_h": 2.0, "kind": "offset", "offset": 5.0, "common": "daq"})),
        sensor("b", json!({"per_week": 5.0, "duration_h": 2.0, "kind": "dropout", "common": "daq"})),
        sensor("c", c),
    ]}))
    .unwrap();
    let events = vec![state(0.0, "IDLE"), state(14.0 * 1440.0, "IDLE")];
    let sampling = {
        let mut v = Sampling::default();
        v.period_min = 1.0;
        v
    };
    readings(&events, &tools(&eq), &sampling, &Context::default()).unwrap().0
}

#[test]
fn sensors_with_a_common_cause_fail_together() {
    let rows = common_cause(None);
    let of = |id: &str| rows.iter().filter(|r| r.sensor_id == id).collect::<Vec<_>>();
    let (a, b, c) = (of("a"), of("b"), of("c"));
    let a_bad: Vec<f64> = a.iter().filter(|r| r.sensor_fault.is_some()).map(|r| r.t).collect();
    let b_times: std::collections::BTreeSet<u64> = b.iter().map(|r| r.t as u64).collect();
    // b reads exactly when a is sound
    assert!(a_bad.len() > 500, "{}", a_bad.len());
    assert_eq!(b.len() + a_bad.len(), a.len());
    assert!(a_bad.iter().all(|t| !b_times.contains(&(*t as u64))));
    // c fails on its own
    let c_bad: Vec<f64> = c.iter().filter(|r| r.sensor_fault.is_some()).map(|r| r.t).collect();
    assert!(c_bad.len() > 500 && c_bad != a_bad);
    // joined to the cause, c fails with a and b
    let rows = common_cause(Some("daq"));
    let joined: Vec<f64> =
        rows.iter().filter(|r| r.sensor_id == "c" && r.sensor_fault.is_some()).map(|r| r.t).collect();
    assert_eq!(joined, a_bad);
}

#[test]
fn a_common_cause_needs_one_rate_and_duration() {
    let sensor = |id: &str, per_week: f64| {
        json!({"id": id, "name": id, "unit": "u", "level": {"IDLE": 1.0},
            "fault": {"per_week": per_week, "duration_h": 1.0, "kind": "dropout", "common": "psu"}})
    };
    let eq: Result<EquipmentType, _> = from_value(
        json!({"id": "E", "name": "E", "footprint_m": [1.0, 1.0], "sensors": [sensor("a", 1.0), sensor("b", 2.0)]}),
    );
    let err = eq.unwrap_err().to_string();
    assert!(err.contains("psu") && err.contains("sensors[1].fault"), "{err}");
}

/// A 60-min job every 2 h for two weeks; with `pm` a PM at day 7, with
/// `fail` a failure at day 10 (repaired after 2 h).
fn jobs(pm: bool, fail: bool) -> Vec<SimEvent> {
    let mut events = vec![state(0.0, "IDLE")];
    let mut t: f64 = 60.0;
    while t < 14.0 * 1440.0 {
        let slot = |day: f64| t >= day * 1440.0 && t < day * 1440.0 + 120.0;
        let (pm_now, fail_now) = (pm && slot(7.0), fail && slot(10.0));
        if pm_now {
            events.push(state(t, "PM"));
            events.push(state(t + 60.0, "IDLE"));
        } else if fail_now {
            let mut e = SimEvent::new(t, EventKind::Failure);
            e.tool_id = Some("E-01".into());
            events.push(e);
            events.push(state(t, "DOWN"));
            let mut e = SimEvent::new(t + 120.0, EventKind::Repair);
            e.tool_id = Some("E-01".into());
            events.push(e);
            events.push(state(t + 120.0, "IDLE"));
        } else {
            let mut e = SimEvent::new(t, EventKind::TrackIn);
            e.tool_id = Some("E-01".into());
            e.lot_id = Some(format!("L{t}").into());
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

fn controlled(sensor: Value, events: &[SimEvent]) -> (Vec<wafertwin_core::SensorReading>, Vec<SimEvent>) {
    let mut x = json!({"id": "x", "name": "x", "unit": "u", "level": {"IDLE": 100.0, "PROD": 100.0, "PM": 0.0},
        "noise_std": 0.5, "high_limit": 110.0});
    x.as_object_mut().unwrap().extend(sensor.as_object().unwrap().clone());
    let eq: EquipmentType = from_value(json!({"id": "E", "name": "E", "footprint_m": [1.0, 1.0],
        "degradation_window_h": 12.0, "sensors": [x]}))
    .unwrap();
    let sampling = {
        let mut v = Sampling::default();
        v.period_min = 5.0;
        v
    };
    readings(events, &tools(&eq), &sampling, &Context::default()).unwrap()
}

#[test]
fn apc_cancels_ageing_and_starts_afresh_after_a_pm() {
    let events = jobs(true, false);
    let (plain, alarms) = controlled(json!({"aging_per_day": 3.0}), &events);
    let (rows, apc_alarms) = controlled(json!({"aging_per_day": 3.0, "apc": {"weight": 0.5}}), &events);
    // 3 a day crosses the limit at 110 after ~3 days without control, never with it
    let pm_t = 7.0 * 1440.0 + 60.0;
    assert!(alarms.iter().all(|a| a.t > 2.5 * 1440.0) && alarms.iter().any(|a| a.t < pm_t), "{}", alarms.len());
    assert!(apc_alarms.is_empty(), "{}", apc_alarms.len());
    let worst = |rows: &[wafertwin_core::SensorReading], from: f64, to: f64| {
        rows.iter()
            .filter(|r| r.t >= from && r.t < to && r.state == "PROD")
            .map(|r| (r.value - 100.0).abs())
            .fold(0.0, f64::max)
    };
    assert!(worst(&plain, 6.0 * 1440.0, 7.0 * 1440.0) > 17.0);
    assert!(worst(&rows, 6.0 * 1440.0, 7.0 * 1440.0) < 3.0);
    // the PM resets ageing and correction alike: right after it no overshoot
    assert!(worst(&rows, pm_t + 60.0, 7.5 * 1440.0) < 3.0);
    // a correction limit lets the ageing through once it is used up (5 + 10 at ~5 days)
    let (_, capped) = controlled(json!({"aging_per_day": 3.0, "apc": {"weight": 0.5, "max_correction": 5.0}}), &events);
    let first = capped.first().map(|a| a.t / 1440.0).unwrap();
    assert!((4.5..5.5).contains(&first), "{first}");
}

#[test]
fn apc_hides_part_of_a_failure_precursor() {
    let events = jobs(false, true);
    let sensor = json!({"drift_to_failure": 30.0});
    let (_, alarms) = controlled(sensor.clone(), &events);
    let mut with = sensor;
    with["apc"] = json!({"weight": 0.5});
    let (_, apc_alarms) = controlled(with, &events);
    let failure = events.iter().find(|e| e.kind == EventKind::Failure).unwrap().t;
    let lead = |a: &[SimEvent]| a.iter().find(|e| e.t < failure).map(|e| failure - e.t);
    // 30 over 12 h crosses +10 8 h ahead; the controller chases the ramp and delays the alarm
    let (plain, apc) = (lead(&alarms).unwrap(), lead(&apc_alarms));
    assert!((440.0..=500.0).contains(&plain), "{plain}");
    assert!(apc.is_none_or(|a| a < plain - 30.0), "{apc:?} vs {plain}");
}

#[test]
fn apc_needs_a_weight_in_0_1() {
    let apc: Result<wafertwin_core::Apc, _> = from_value(json!({"weight": 1.5}));
    assert!(apc.unwrap_err().to_string().contains("weight"));
}

#[test]
fn the_apc_correction_warns_of_a_failure_earlier_than_the_corrected_readings() {
    let events = jobs(false, true);
    let failure = events.iter().find(|e| e.kind == EventKind::Failure).unwrap().t;
    let (_, limits) = controlled(json!({"drift_to_failure": 30.0, "apc": {"weight": 0.5}}), &events);
    let (_, both) =
        controlled(json!({"drift_to_failure": 30.0, "apc": {"weight": 0.5, "alarm_correction": 4.0}}), &events);
    let apc: Vec<&SimEvent> = both.iter().filter(|e| e.sensor_id.as_deref() == Some("x:apc")).collect();
    // one alarm, at a job's end (the correction moves then), carrying the correction
    assert_eq!(apc.len(), 1);
    assert!(apc[0].value.unwrap() >= 4.0);
    // the controller's effort shows the ramp before the corrected readings cross 110:
    // 420 against 320 min ahead of the failure
    let first_limit = limits.iter().find(|e| e.t < failure).unwrap().t;
    assert_eq!(failure - apc[0].t, 420.0);
    assert_eq!(failure - first_limit, 320.0);
    // the limit alarms stay as they were
    let limit_only: Vec<f64> = both.iter().filter(|e| e.sensor_id.as_deref() == Some("x")).map(|e| e.t).collect();
    assert_eq!(limit_only, limits.iter().map(|e| e.t).collect::<Vec<_>>());
}

#[test]
fn the_apc_alarm_rearms_at_a_pm() {
    // ageing 3 a day: the correction reaches 4 after ~1.5 days, before and after the PM
    let events = jobs(true, false);
    let (_, alarms) =
        controlled(json!({"aging_per_day": 3.0, "apc": {"weight": 0.5, "alarm_correction": 4.0}}), &events);
    let days: Vec<f64> = alarms.iter().map(|e| e.t / 1440.0).collect();
    assert_eq!(days.len(), 2, "{days:?}");
    assert!((1.0..2.0).contains(&days[0]) && (8.0..9.5).contains(&days[1]), "{days:?}");
    assert!(alarms.iter().all(|e| e.sensor_id.as_deref() == Some("x:apc")));
}

/// As [`controlled`], with the tool's setting adding `offset` to sensor x from the start.
fn offset_tool(sensor: Value, events: &[SimEvent], offset: f64) -> Vec<SimEvent> {
    let mut x = json!({"id": "x", "name": "x", "unit": "u", "level": {"IDLE": 100.0, "PROD": 100.0, "PM": 0.0},
        "noise_std": 0.5, "high_limit": 110.0});
    x.as_object_mut().unwrap().extend(sensor.as_object().unwrap().clone());
    let eq: EquipmentType = from_value(json!({"id": "E", "name": "E", "footprint_m": [1.0, 1.0],
        "degradation_window_h": 12.0, "sensors": [x]}))
    .unwrap();
    let sampling = {
        let mut v = Sampling::default();
        v.period_min = 5.0;
        v
    };
    let ctx = Context {
        settings: vec![from_value(json!({"tool_id": "E-01", "offsets": {"x": offset}})).unwrap()],
        ..Context::default()
    };
    readings(events, &tools(&eq), &sampling, &ctx).unwrap().1
}

#[test]
fn a_baseline_spares_a_tools_own_offset_and_still_sees_the_precursor() {
    let events = jobs(true, true);
    let failure = events.iter().find(|e| e.kind == EventKind::Failure).unwrap().t;
    let apc_alarms = |a: Vec<SimEvent>| -> Vec<(f64, f64)> {
        a.into_iter().filter(|e| e.sensor_id.as_deref() == Some("x:apc")).map(|e| (e.t, e.value.unwrap())).collect()
    };
    let sensor = |baseline: Option<u32>| {
        let mut apc = json!({"weight": 0.5, "alarm_correction": 4.0});
        if let Some(n) = baseline {
            apc["baseline_jobs"] = json!(n);
        }
        json!({"drift_to_failure": 30.0, "apc": apc})
    };
    // an offset of 6 the controller cancels: without a baseline an alarm
    // early in every cycle (the start, after the PM at day 7, after the
    // repair), and the precursor finds the alarm already spent
    let plain = apc_alarms(offset_tool(sensor(None), &events, 6.0));
    let days: Vec<f64> = plain.iter().map(|a| (a.0 / 1440.0 * 10.0).round() / 10.0).collect();
    assert_eq!(days, vec![0.2, 7.3, 10.3]);
    assert!(plain.iter().all(|a| a.0 > failure || a.0 < failure - 12.0 * 60.0), "{plain:?}");
    // with a baseline after 5 jobs only the precursor, 7 h ahead
    let based = apc_alarms(offset_tool(sensor(Some(5)), &events, 6.0));
    assert_eq!(based.len(), 1, "{based:?}");
    assert_eq!(failure - based[0].0, 420.0);
    assert!(based[0].1 >= 4.0, "the value is the change from the baseline");
}

#[test]
fn a_baseline_needs_an_alarm_level() {
    let apc: Result<wafertwin_core::Apc, _> = from_value(json!({"weight": 0.5, "baseline_jobs": 3}));
    assert!(apc.unwrap_err().to_string().contains("alarm_correction"));
}
