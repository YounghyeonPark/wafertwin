//! Lots scrapped by a failure during processing (`EquipmentType::scrap_on_failure`).

use std::collections::{BTreeMap, HashMap, HashSet};

use serde_json::{Value, json};
use wafertwin_core::{
    BatchPolicy, EquipmentType, EventKind, Layout, ProductSpec, Registry, Route, Scenario, SimEvent, from_value,
};
use wafertwin_sim::{SimInput, run};

/// Three groups of one tool: A (batches of 2, setups), B, C; a queue time
/// limit from A to B; a lot every 40 minutes for 60 days. `eq` goes into A
/// and B, `set` changes the scenario.
fn simulate(eq: Value, limit: Value, set: impl FnOnce(&mut Scenario)) -> Vec<SimEvent> {
    let products: Vec<ProductSpec> = vec![
        from_value(json!({"id": "P", "name": "P", "route_id": "R", "wafer_starts_per_month": 25.0 * 1080.0})).unwrap(),
    ];
    let route: Route = from_value(json!({"id": "R", "steps": [
        {"id": "a", "name": "a", "tool_group": "A", "process_time_min": 50.0, "batch_size_lots": 2,
         "setup": "S", "setup_min": 5.0, "setup_always": true, "queue_time_limit": limit},
        {"id": "b", "name": "b", "tool_group": "B", "process_time_min": 25.0},
        {"id": "c", "name": "c", "tool_group": "C", "process_time_min": 10.0}
    ]}))
    .unwrap();
    let routes = BTreeMap::from([("R".to_string(), route)]);
    let mut equipment = BTreeMap::new();
    for g in ["A", "B", "C"] {
        let mut e = json!({"id": g, "name": g, "footprint_m": [2.0, 3.0]});
        if g != "C" {
            let e = e.as_object_mut().unwrap();
            e.extend(json!({"mtbf_h": 20.0, "mttr_h": 1.0}).as_object().unwrap().clone());
            e.extend(eq.as_object().unwrap().clone());
        }
        equipment.insert(g.to_string(), from_value::<EquipmentType>(e).unwrap());
    }
    let groups: Vec<_> = ["A", "B", "C"]
        .iter()
        .map(|g| from_value(json!({"id": g, "equipment_type": g, "count": 1})).unwrap())
        .collect();
    let layout = Layout::default();
    let scenario = Scenario::new("scrap").with(|s| {
        s.horizon_h = 24.0 * 60.0;
        s.transport_min = Some(1.0);
        set(s);
    });
    let mut registry = Registry::new();
    wafertwin_sim::register(&mut registry);
    run(SimInput::new(&products, &routes, &groups, &layout, &scenario, &equipment), &registry).unwrap()
}

fn scrap(p: f64) -> Value {
    json!({ "scrap_on_failure": p })
}

fn of(events: &[SimEvent], kind: EventKind) -> Vec<&SimEvent> {
    events.iter().filter(|e| e.kind == kind).collect()
}

/// Lots in the line after each release, ship and scrap: the most, and at the end.
fn wip(events: &[SimEvent]) -> (i64, i64) {
    let (mut now, mut most) = (0, 0);
    for e in events {
        now += match e.kind {
            EventKind::LotRelease => 1,
            EventKind::LotShip | EventKind::LotScrap => -1,
            _ => 0,
        };
        most = most.max(now);
    }
    (most, now)
}

#[test]
fn a_failure_while_processing_scraps_the_whole_job() {
    let events = simulate(scrap(1.0), Value::Null, |_| {});
    let mut state: HashMap<&str, &str> = HashMap::new();
    let mut inside: HashMap<&str, HashSet<&str>> = HashMap::new();
    let mut gone: HashSet<&str> = HashSet::new();
    let (mut from_setup, mut from_idle, mut hit) = (0, 0, 0);
    let mut expected: HashMap<&str, usize> = HashMap::new();
    for e in &events {
        if let Some(lot) = e.lot_id.as_deref() {
            assert!(!gone.contains(lot), "{lot} goes on after its scrap: {e:?}");
        }
        let tool = e.tool_id.as_deref().unwrap_or("");
        match e.kind {
            EventKind::TrackIn => {
                inside.entry(tool).or_default().insert(e.lot_id.as_deref().unwrap());
            }
            EventKind::TrackOut => {
                inside.get_mut(tool).unwrap().remove(e.lot_id.as_deref().unwrap());
            }
            EventKind::Failure => match state.get(tool).copied() {
                Some("PROD") => {
                    hit += 1;
                    expected.insert(tool, inside[tool].len());
                }
                Some("SETUP") => from_setup += 1,
                _ => from_idle += 1,
            },
            EventKind::LotScrap => {
                assert_eq!(e.value, Some(25.0));
                assert!(e.step_id.is_some());
                *expected.get_mut(tool).expect("only a failure in PROD scraps") -= 1;
                inside.get_mut(tool).unwrap().remove(e.lot_id.as_deref().unwrap());
                gone.insert(e.lot_id.as_deref().unwrap());
            }
            EventKind::ToolState => {
                state.insert(tool, e.state.as_deref().unwrap());
            }
            EventKind::Repair => assert_eq!(expected.remove(tool).unwrap_or(0), 0, "a lot of the job was kept"),
            _ => {}
        }
    }
    assert!(hit > 50 && from_setup > 0 && from_idle > 10, "{hit} {from_setup} {from_idle}");
    // batches of two at A
    assert!(gone.len() > hit, "{} {hit}", gone.len());
    let (_, left) = wip(&events);
    assert!((0..20).contains(&left), "{left}");
}

#[test]
fn the_share_scrapped_follows_the_probability_and_the_failures_stay() {
    let failures =
        |ev: &[SimEvent]| of(ev, EventKind::Failure).iter().map(|e| (e.tool_id.clone(), e.t)).collect::<Vec<_>>();
    let none = simulate(json!({}), Value::Null, |_| {});
    assert_eq!(none, simulate(scrap(0.0), Value::Null, |_| {}));
    assert!(of(&none, EventKind::LotScrap).is_empty());
    let (half, all) = (simulate(scrap(0.5), Value::Null, |_| {}), simulate(scrap(1.0), Value::Null, |_| {}));
    assert_eq!(failures(&none), failures(&half));
    assert_eq!(failures(&none), failures(&all));
    let n = |ev: &[SimEvent]| of(ev, EventKind::LotScrap).len() as f64;
    assert!((0.3..0.7).contains(&(n(&half) / n(&all))), "{} {}", n(&half), n(&all));
    assert!(of(&all, EventKind::LotShip).len() < of(&half, EventKind::LotShip).len());
}

#[test]
fn a_scrapped_lot_makes_room_in_the_line() {
    // were a scrapped lot still counted, each cap would close the line for good
    let conwip =
        simulate(scrap(1.0), Value::Null, |s| s.release_control = Some(from_value(json!({"wip_lots": 6})).unwrap()));
    let (most, _) = wip(&conwip);
    assert!(most <= 6, "{most}");
    let workload = simulate(scrap(1.0), Value::Null, |s| {
        s.release_control = Some(from_value(json!({"bottleneck_h": 3.0, "bottleneck": "B"})).unwrap());
    });
    let gated = simulate(scrap(1.0), json!({"to_step": "b", "max_min": 600.0, "max_lots": 4}), |_| {});
    let ahead = simulate(scrap(1.0), Value::Null, |s| s.batch_policy = BatchPolicy::LookAhead);
    for (name, ev) in [("conwip", conwip), ("workload", workload), ("gate", gated), ("look-ahead", ahead)] {
        assert!(of(&ev, EventKind::LotScrap).len() > 30, "{name}");
        // it still ships in the last days
        let late = of(&ev, EventKind::LotShip).iter().filter(|e| e.t > 58.0 * 1440.0).count();
        assert!(late > 30, "{name}: {late}");
    }
}
