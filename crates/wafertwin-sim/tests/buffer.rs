//! Bay buffers: a full bay sends lots to the nearest stocker.

use std::collections::{BTreeMap, HashMap};

use serde_json::json;
use wafertwin_core::{
    AmhsGraph, Bay, BayBuffer, EventKind, Layout, Placement, ProductSpec, Registry, Route, Scenario, SimEvent,
    from_value,
};
use wafertwin_sim::{SimError, SimInput, run};

const MONTH_MIN: f64 = 30.0 * 24.0 * 60.0;

/// Group A (2 tools, 10 min, bay A at x 0) and B (1 tool, 30 min, bay B at
/// x 100 m); route A, B, A; lots at exponential intervals of 34 min on
/// average, so a queue builds at B now and then; 10 days. With `stockers`,
/// a buffer stocker in the middle of the loop's lane.
fn simulate(buffer: Option<BayBuffer>, stockers: bool, vehicles: bool) -> Result<Vec<SimEvent>, SimError> {
    let products: Vec<ProductSpec> = vec![
        from_value(json!({"id": "P", "name": "P", "route_id": "R", "release_dist": "exponential",
                          "wafer_starts_per_month": 25.0 * MONTH_MIN / 34.0}))
        .unwrap(),
    ];
    let steps: Vec<_> = [("A", 10.0), ("B", 30.0), ("A", 10.0)]
        .iter()
        .enumerate()
        .map(|(k, (g, m))| json!({"id": format!("s{k}"), "name": "s", "tool_group": g, "process_time_min": m}))
        .collect();
    let routes: BTreeMap<String, Route> =
        [("R".to_string(), from_value(json!({"id": "R", "steps": steps})).unwrap())].into();
    let groups: Vec<_> = [("A", 2), ("B", 1)]
        .iter()
        .map(|(g, n)| from_value(json!({"id": g, "equipment_type": g, "count": n})).unwrap())
        .collect();
    let bay = |id: &str, x: f64| Bay {
        id: id.into(),
        x_m: x,
        y_m: 0.0,
        width_m: 10.0,
        length_m: 20.0,
        faces: Default::default(),
    };
    let place = |tool: &str, group: &str| Placement {
        tool_id: tool.into(),
        tool_group: group.into(),
        bay: group.into(),
        x_m: 0.0,
        y_m: 0.0,
        rotation_deg: 0.0,
    };
    let layout = Layout {
        id: "l".into(),
        site_id: "s".into(),
        bays: vec![bay("A", 0.0), bay("B", 100.0)],
        placements: vec![place("A-01", "A"), place("A-02", "A"), place("B-01", "B")],
        issues: vec![],
    };
    let mut rails: AmhsGraph = wafertwin_amhs::build_loop(&layout, 1.0, 4);
    if stockers {
        rails = wafertwin_amhs::add_lane_stockers(&rails, "BUF").unwrap();
    }
    let scenario = Scenario {
        horizon_h: 240.0,
        failures: false,
        vehicle_contention: vehicles,
        bay_buffer: buffer,
        ..Scenario::new("buffer")
    };
    let mut registry = Registry::new();
    wafertwin_sim::register(&mut registry);
    let (equipment, recipes) = (BTreeMap::new(), BTreeMap::new());
    let input = SimInput {
        products: &products,
        routes: &routes,
        tool_groups: &groups,
        layout: &layout,
        scenario: &scenario,
        amhs: Some(&rails),
        equipment: &equipment,
        recipes: &recipes,
    };
    run(input, &registry)
}

fn count(events: &[SimEvent], kind: EventKind) -> usize {
    events.iter().filter(|e| e.kind == kind).count()
}

fn per_tool(n: u32) -> Option<BayBuffer> {
    Some(BayBuffer { lots_per_tool: n, ..BayBuffer::default() })
}

#[test]
fn a_full_bay_sends_lots_to_the_stocker_and_takes_them_back() {
    for vehicles in [false, true] {
        let plain = simulate(None, true, vehicles).unwrap();
        let events = simulate(per_tool(1), true, vehicles).unwrap();
        assert_eq!(count(&plain, EventKind::Store), 0);
        let stores = count(&events, EventKind::Store);
        assert!(stores > 20, "{stores} lots stored");
        assert!(stores >= count(&events, EventKind::Retrieve));

        // a bay never holds more waiting lots than its tools (A 2, B 1); each
        // stored lot waited in the stocker and moved on to its bay
        let mut waiting: HashMap<&str, i32> = HashMap::new();
        let mut stored: HashMap<&str, f64> = HashMap::new();
        let mut retrieved: HashMap<&str, ()> = HashMap::new();
        for e in &events {
            let lot = e.lot_id.as_deref().unwrap_or("");
            match e.kind {
                EventKind::Queue => *waiting.entry(e.location.as_deref().unwrap()).or_default() += 1,
                EventKind::TrackIn => *waiting.entry(&e.tool_id.as_deref().unwrap()[..1]).or_default() -= 1,
                EventKind::Store => {
                    assert_eq!(e.location.as_deref(), Some("BUF-0"));
                    stored.insert(lot, e.t);
                }
                EventKind::Retrieve => {
                    let t0 = stored.remove(lot).expect("stored before");
                    assert!((e.value.unwrap() - (e.t - t0)).abs() < 1e-9);
                    retrieved.insert(lot, ());
                }
                EventKind::MoveEnd if retrieved.remove(lot).is_some() => {
                    assert_ne!(e.location.as_deref(), Some("BUF-0"), "{lot} goes to its bay");
                }
                _ => {}
            }
            let (a, b) = (waiting.get("A").copied().unwrap_or(0), waiting.get("B").copied().unwrap_or(0));
            assert!(a <= 2 && b <= 1, "A {a}, B {b} lots waiting at t = {}", e.t);
        }
        // the bottleneck keeps running: about the same lots shipped
        let (a, b) = (count(&plain, EventKind::LotShip) as f64, count(&events, EventKind::LotShip) as f64);
        assert!((a - b).abs() <= 0.03 * a, "shipped {a} without, {b} with bay buffers");
    }
}

#[test]
fn a_larger_buffer_stores_fewer_lots() {
    let one = count(&simulate(per_tool(1), true, false).unwrap(), EventKind::Store);
    let three = count(&simulate(per_tool(3), true, false).unwrap(), EventKind::Store);
    let fixed = count(&simulate(Some(BayBuffer { lots: 2, lots_per_tool: 1 }), true, false).unwrap(), EventKind::Store);
    assert!(three < one, "{one} -> {three}");
    assert_eq!(three, fixed, "2 + 1 per tool = 3 per tool for one tool");
}

#[test]
fn bay_buffers_need_a_stocker() {
    assert!(matches!(simulate(per_tool(1), false, false), Err(SimError::BufferWithoutStocker)));
}
