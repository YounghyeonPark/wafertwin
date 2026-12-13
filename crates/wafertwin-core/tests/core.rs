//! Behaviour of wafertwin-core, ported from tests/test_core.py.

use std::cell::RefCell;
use std::rc::Rc;

use wafertwin_core::plugins::{Dispatcher, PluginError, QueueEntry, config_error};
use wafertwin_core::*;

#[test]
fn schema_rejects_unknown_fields() {
    let err = from_json::<ProductSpec>(
        r#"{"id": "p", "name": "x", "route_id": "r", "wafer_starts_per_month": 100, "colour": "red"}"#,
    )
    .unwrap_err();
    assert!(err.to_string().contains("colour"), "{err}");
}

#[test]
fn schema_checks_constraints_with_paths() {
    let err = from_json::<Route>(
        r#"{"id": "r", "steps": [
            {"id": "s1", "name": "ok", "tool_group": "ETCH", "process_time_min": 10},
            {"id": "s2", "name": "bad", "tool_group": "ETCH", "process_time_min": 0, "batch_size_lots": 0}
        ]}"#,
    )
    .unwrap_err();
    let CoreError::Invalid(ValidationError(issues)) = err else { panic!("{err}") };
    let paths: Vec<_> = issues.iter().map(|i| i.path.as_str()).collect();
    assert_eq!(paths, ["Route.steps[1].process_time_min", "Route.steps[1].batch_size_lots"]);

    assert!(from_json::<Recipe>(r#"{"id": "r", "equipment_type": "E", "phases": []}"#).is_err());
    assert!(from_json::<ToolGroup>(r#"{"id": "g", "equipment_type": "E", "count": 0}"#).is_err());
    assert!(
        from_json::<ProductSpec>(
            r#"{"id": "p", "name": "x", "route_id": "r", "wafer_starts_per_month": 1, "lot_size": 0}"#
        )
        .is_err()
    );
}

#[test]
fn defaults_are_filled() {
    let p: ProductSpec =
        from_json(r#"{"id": "p", "name": "x", "route_id": "r", "wafer_starts_per_month": 100}"#).unwrap();
    assert_eq!(p.lot_size, 25);
    let s: SensorSpec = from_json(r#"{"id": "s", "name": "S", "unit": "C", "level": {"IDLE": 1}}"#).unwrap();
    assert_eq!(s.drift_states, ["PROD", "IDLE"]);
    let e: SimEvent = from_json(r#"{"t": 1, "kind": "repair"}"#).unwrap();
    assert_eq!(e.source, Source::Sim);
}

#[test]
fn event_bus_delivers_kind_then_all() {
    let seen = Rc::new(RefCell::new(Vec::new()));
    let mut bus = EventBus::new();
    let s = seen.clone();
    bus.subscribe(Topic::All, move |e| s.borrow_mut().push(format!("all:{}", e.kind)));
    let s = seen.clone();
    bus.subscribe(EventKind::TrackIn, move |e| s.borrow_mut().push(format!("kind:{}", e.kind)));

    bus.publish(&SimEvent::new(1.5, EventKind::TrackIn));
    bus.publish(&SimEvent::new(2.0, EventKind::TrackOut));
    assert_eq!(*seen.borrow(), ["kind:track_in", "all:track_in", "all:track_out"]);
}

#[test]
fn jsonl_round_trip() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("nested/e.jsonl");
    let ev = {
        let mut v = SimEvent::new(1.5, EventKind::TrackIn);
        v.lot_id = Some("L1".into());
        v.tool_id = Some("ETCH-01".into());
        v
    };
    assert_eq!(write_jsonl([&ev], &path).unwrap(), 1);
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        "{\"t\":1.5,\"kind\":\"track_in\",\"lot_id\":\"L1\",\"tool_id\":\"ETCH-01\",\"source\":\"sim\"}\n"
    );
    let back: Vec<_> = read_jsonl(&path).unwrap().collect::<Result<_, _>>().unwrap();
    assert_eq!(back, [ev]);
}

#[test]
fn jsonl_skips_blank_lines_and_reports_bad_ones() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("e.jsonl");
    std::fs::write(&path, "{\"t\":1,\"kind\":\"queue\"}\n\n   \n{\"t\":2,\"kind\":\"nope\"}\n").unwrap();
    let items: Vec<_> = read_jsonl(&path).unwrap().collect();
    assert_eq!(items.len(), 2);
    assert!(items[0].is_ok());
    let err = items[1].as_ref().unwrap_err();
    assert!(matches!(err, CoreError::Jsonl { line: 4, .. }), "{err}");
}

#[test]
fn ids() {
    assert_eq!(fab_uri("tool", "ETCH-01", Some("3")), "fab://tool/ETCH-01@3");
    assert_eq!(usd_name("1-bay"), "_1_bay");
}

struct Noop;
impl Dispatcher for Noop {
    fn pick(&self, _: &[QueueEntry], _: f64) -> usize {
        0
    }
}

#[test]
fn registry_unknown_name_lists_options() {
    let mut registry = Registry::new();
    registry.dispatchers.register("noop", |_| Ok(Box::new(Noop)));
    let err = registry.dispatchers.get("missing").err().unwrap();
    assert_eq!(
        err,
        PluginError::Unknown { group: "dispatchers", name: "missing".into(), available: vec!["noop".into()] }
    );
    assert!(err.to_string().contains("noop"));
    assert!(registry.dispatchers.get("noop").is_ok());
}

#[test]
fn registry_passes_config_and_reports_its_errors() {
    let mut registry = Registry::new();
    registry.dispatchers.register("needs-path", |cfg| match cfg.get("path") {
        Some(_) => Ok(Box::new(Noop)),
        None => config_error("needs a 'path'"),
    });
    assert!(registry.dispatchers.get_with("needs-path", &serde_json::json!({"path": "x"})).is_ok());
    let err = registry.dispatchers.get("needs-path").err().unwrap();
    assert_eq!(err.to_string(), "dispatchers plugin \"needs-path\": needs a 'path'");
}

#[test]
fn canonical_types_default_to_their_serde_defaults() {
    // required fields empty or zero, the rest as a JSON object without them gives
    let p = ProductSpec::default();
    assert_eq!((p.id.as_str(), p.lot_size, p.wafer_starts_per_month), ("", 25, 0.0));
    let s = Scenario::default();
    assert_eq!(s, Scenario::new(""));
    assert_eq!(s.max_batch_wait_min, 60.0);
    assert!(s.failures);
    assert_eq!(ToolGroup::default().dispatch_rule, "fifo");
    assert_eq!(AmhsGraph::default().vehicles, 10);
    let e = EquipmentType::default();
    assert_eq!(e, from_value(serde_json::json!({"id": "", "name": "", "footprint_m": [0.0, 0.0]})).unwrap());
    // and the rest of them build
    let _ = (SiteSpec::default(), Step::default(), SensorSpec::default(), SetupChange::default());
    let _ = (ConditionMonitoring::default(), Layout::default(), Bay::default(), Placement::default());
    let _ = (AmhsNode::default(), AmhsEdge::default(), SensorReading::default(), BayBuffer::default());
}

#[test]
fn with_sets_fields_of_a_non_exhaustive_type() {
    let s = Scenario::new("x").with(|s| {
        s.horizon_h = 12.0;
        s.reserve_ahead = true;
    });
    assert_eq!((s.id.as_str(), s.horizon_h, s.reserve_ahead), ("x", 12.0, true));
    let e = SimEvent::new(1.5, EventKind::Queue).with(|e| e.lot_id = Some("L1".into()));
    assert_eq!(e.lot_id.as_deref(), Some("L1"));
}
