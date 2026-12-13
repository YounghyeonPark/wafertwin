//! Bay buffers: a full bay sends lots to the nearest stocker.

use std::collections::{BTreeMap, HashMap};

use serde_json::json;
use wafertwin_core::{
    AmhsGraph, Bay, BayBuffer, EventKind, Layout, Placement, ProductSpec, Registry, Route, Scenario, SimEvent,
    from_value,
};
use wafertwin_sim::{SimError, SimInput, run_with};

const MONTH_MIN: f64 = 30.0 * 24.0 * 60.0;

/// Group A (2 tools, 10 min, bay A at x 0) and B (1 tool, 30 min, bay B at
/// x 100 m); route A, B, A; lots at exponential intervals of 34 min on
/// average, so a queue builds at B now and then; 10 days. With `stockers`
/// 1, a buffer stocker in the middle of the loop's lane; 2, also the line's
/// stocker STK east of bay B.
fn simulate(buffer: Option<BayBuffer>, stockers: u8, vehicles: bool) -> Result<Vec<SimEvent>, SimError> {
    let (events, done) = simulate_until(buffer, stockers, vehicles);
    done.map(|()| events)
}

/// The events up to the end or an error (streamed), and how the run ended.
fn simulate_until(buffer: Option<BayBuffer>, stockers: u8, vehicles: bool) -> (Vec<SimEvent>, Result<(), SimError>) {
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
    let bay = |id: &str, x: f64| {
        let mut v = Bay::default();
        v.id = id.into();
        v.x_m = x;
        v.y_m = 0.0;
        v.width_m = 10.0;
        v.length_m = 20.0;
        v.faces = Default::default();
        v
    };
    let place = |tool: &str, group: &str| {
        let mut v = Placement::default();
        v.tool_id = tool.into();
        v.tool_group = group.into();
        v.bay = group.into();
        v.x_m = 0.0;
        v.y_m = 0.0;
        v.rotation_deg = 0.0;
        v
    };
    let layout = {
        let mut v = Layout::default();
        v.id = "l".into();
        v.site_id = "s".into();
        v.bays = vec![bay("A", 0.0), bay("B", 100.0)];
        v.placements = vec![place("A-01", "A"), place("A-02", "A"), place("B-01", "B")];
        v.issues = vec![];
        v
    };
    let mut rails: AmhsGraph = wafertwin_amhs::build_loop(&layout, 1.0, 4);
    if stockers >= 2 {
        rails = wafertwin_amhs::add_stocker(&rails, "STK", 120.0).unwrap();
    }
    if stockers >= 1 {
        rails = wafertwin_amhs::add_lane_stockers(&rails, "BUF").unwrap();
    }
    let scenario = {
        let mut v = Scenario::new("buffer");
        v.horizon_h = 240.0;
        v.failures = false;
        v.vehicle_contention = vehicles;
        v.bay_buffer = buffer;
        v
    };
    let mut registry = Registry::new();
    wafertwin_sim::register(&mut registry);
    let (equipment, recipes) = (BTreeMap::new(), BTreeMap::new());
    let input = {
        let mut v = SimInput::new(&products, &routes, &groups, &layout, &scenario, &equipment);
        v.amhs = Some(&rails);
        v.recipes = &recipes;
        v
    };
    let mut events = Vec::new();
    let done = run_with(input, &registry, &mut |batch| events.append(batch));
    (events, done)
}

fn count(events: &[SimEvent], kind: EventKind) -> usize {
    events.iter().filter(|e| e.kind == kind).count()
}

fn per_tool(n: u32) -> Option<BayBuffer> {
    Some({
        let mut v = BayBuffer::default();
        v.lots_per_tool = n;
        v
    })
}

#[test]
fn a_full_bay_sends_lots_to_the_stocker_and_takes_them_back() {
    for vehicles in [false, true] {
        let plain = simulate(None, 1, vehicles).unwrap();
        let events = simulate(per_tool(1), 1, vehicles).unwrap();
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
    let one = count(&simulate(per_tool(1), 1, false).unwrap(), EventKind::Store);
    let three = count(&simulate(per_tool(3), 1, false).unwrap(), EventKind::Store);
    let fixed = {
        let mut v = BayBuffer::default();
        v.lots = 2;
        v.lots_per_tool = 1;
        v
    };
    let fixed = count(&simulate(Some(fixed), 1, false).unwrap(), EventKind::Store);
    assert!(three < one, "{one} -> {three}");
    assert_eq!(three, fixed, "2 + 1 per tool = 3 per tool for one tool");
}

#[test]
fn bay_buffers_need_a_stocker() {
    assert!(matches!(simulate(per_tool(1), 0, false), Err(SimError::BufferWithoutStocker)));
}

/// Per stocker: the most lots between their `store` and `retrieve`.
fn most_stored(events: &[SimEvent]) -> BTreeMap<String, i32> {
    let (mut now, mut most) = (BTreeMap::<String, i32>::new(), BTreeMap::<String, i32>::new());
    for e in events {
        let d = match e.kind {
            EventKind::Store => 1,
            EventKind::Retrieve => -1,
            _ => continue,
        };
        let at = e.location.as_deref().unwrap().to_string();
        let n = now.entry(at.clone()).or_default();
        *n += d;
        let m = most.entry(at).or_default();
        *m = (*m).max(*n);
    }
    most
}

#[test]
fn a_full_stocker_passes_lots_to_the_next_one() {
    let open = simulate(per_tool(1), 2, false).unwrap();
    let most = most_stored(&open);
    assert!(most.values().any(|&n| n > 1), "unlimited stockers hold several lots: {most:?}");

    let small = {
        let mut v = BayBuffer::default();
        v.lots_per_tool = 1;
        v.stocker_lots = 1;
        v
    };
    let events = simulate(Some(small), 2, false).unwrap();
    let most = most_stored(&events);
    assert_eq!(most.len(), 2, "both stockers take lots: {most:?}");
    assert!(most.values().all(|&n| n == 1), "a stocker holds one lot: {most:?}");
    // with no room left lots go to their bays: still about the same shipped
    let (a, b) = (count(&open, EventKind::LotShip) as f64, count(&events, EventKind::LotShip) as f64);
    assert!((a - b).abs() <= 0.03 * a, "shipped {a} with open, {b} with small stockers");
}

#[test]
fn the_crane_handles_one_lot_at_a_time() {
    let plain = simulate(per_tool(1), 1, false).unwrap();
    let slow = {
        let mut v = BayBuffer::default();
        v.lots_per_tool = 1;
        v.handling_min = 2.0;
        v
    };
    let events = simulate(Some(slow), 1, false).unwrap();
    assert!(count(&events, EventKind::Store) > 20);
    // the crane's store and retrieve times are at least its handling apart
    let times: Vec<f64> =
        events.iter().filter(|e| matches!(e.kind, EventKind::Store | EventKind::Retrieve)).map(|e| e.t).collect();
    assert!(times.windows(2).all(|w| w[1] - w[0] >= 2.0 - 1e-9), "crane busy twice at once");
    // a lot is stored and then retrieved: at least one handling in the stocker
    for e in events.iter().filter(|e| e.kind == EventKind::Retrieve) {
        assert!(e.value.unwrap() >= 2.0 - 1e-9, "{e:?}");
    }
    let mean = |ev: &[SimEvent]| {
        let v: Vec<f64> = ev.iter().filter(|e| e.kind == EventKind::Retrieve).map(|e| e.value.unwrap()).collect();
        v.iter().sum::<f64>() / v.len() as f64
    };
    assert!(mean(&events) > mean(&plain), "handling makes the stay longer");
}

#[test]
fn handling_must_not_be_negative() {
    let bad = serde_json::json!({"id": "s", "bay_buffer": {"lots_per_tool": 1, "handling_min": -1.0}});
    assert!(from_value::<Scenario>(bad).is_err());
}

#[test]
fn two_cranes_work_side_by_side() {
    let two = {
        let mut v = BayBuffer::default();
        v.lots_per_tool = 1;
        v.handling_min = 4.0;
        v.cranes = 2;
        v
    };
    let events = simulate(Some(two.clone()), 1, false).unwrap();
    let times: Vec<f64> =
        events.iter().filter(|e| matches!(e.kind, EventKind::Store | EventKind::Retrieve)).map(|e| e.t).collect();
    assert!(times.len() > 40);
    // never three crane moves within one handling, but two now and then
    assert!(times.windows(3).all(|w| w[2] - w[0] >= 4.0 - 1e-9), "three cranes at once");
    assert!(times.windows(2).any(|w| w[1] - w[0] < 4.0 - 1e-9), "the second crane never worked");
    let one = simulate(
        Some({
            let mut v = two;
            v.cranes = 1;
            v
        }),
        1,
        false,
    )
    .unwrap();
    // mean minutes from reaching the stocker to being put away
    let put = |ev: &[SimEvent]| {
        let mut at: HashMap<&str, f64> = HashMap::new();
        let mut v = Vec::new();
        for e in ev {
            let lot = e.lot_id.as_deref().unwrap_or("");
            match e.kind {
                EventKind::MoveEnd => drop(at.insert(lot, e.t)),
                EventKind::Store => v.push(e.t - at[lot]),
                _ => {}
            }
        }
        v.iter().sum::<f64>() / v.len() as f64
    };
    let (two, one) = (put(&events), put(&one));
    assert!(two >= 4.0 - 1e-9 && two < one, "put away in {two} min with two cranes, {one} with one");
}

/// Per step: the stockers its stored lots went to.
fn stockers_per_step(events: &[SimEvent]) -> BTreeMap<String, std::collections::BTreeSet<String>> {
    let mut by: BTreeMap<String, std::collections::BTreeSet<String>> = BTreeMap::new();
    for e in events.iter().filter(|e| e.kind == EventKind::Store) {
        by.entry(e.step_id.as_deref().unwrap().to_string())
            .or_default()
            .insert(e.location.as_deref().unwrap().to_string());
    }
    by
}

#[test]
fn a_busy_crane_sends_lots_to_another_stocker() {
    // without handling every step's lots go to its bay's nearest stocker
    let near = stockers_per_step(&simulate(per_tool(1), 2, false).unwrap());
    assert!(near.values().all(|s| s.len() == 1), "{near:?}");
    // a slow crane: lots of a step also go to the other stocker
    let slow = {
        let mut v = BayBuffer::default();
        v.lots_per_tool = 1;
        v.handling_min = 10.0;
        v
    };
    let spread = stockers_per_step(&simulate(Some(slow), 2, false).unwrap());
    assert!(spread.values().any(|s| s.len() == 2), "{spread:?}");
}

fn at_origin(n: u32) -> Option<BayBuffer> {
    Some({
        let mut v = BayBuffer::default();
        v.lots_per_tool = n;
        v.hold_at_origin = true;
        v
    })
}

#[test]
fn held_at_origin_a_lot_waits_where_it_is() {
    for vehicles in [false, true] {
        let events = simulate(at_origin(1), 0, vehicles).unwrap(); // no stocker needed
        let holds = count(&events, EventKind::Store);
        assert!(holds > 20, "{holds} lots held");
        let mut held: HashMap<&str, (f64, &str)> = HashMap::new();
        let mut waiting: HashMap<&str, i32> = HashMap::new();
        let mut moving: HashMap<&str, &str> = HashMap::new();
        for e in &events {
            let lot = e.lot_id.as_deref().unwrap_or("");
            match e.kind {
                EventKind::Queue => *waiting.entry(e.location.as_deref().unwrap()).or_default() += 1,
                EventKind::TrackIn => *waiting.entry(&e.tool_id.as_deref().unwrap()[..1]).or_default() -= 1,
                EventKind::MoveEnd => drop(moving.insert(lot, e.location.as_deref().unwrap())),
                EventKind::Store => {
                    // at the bay it left (A or B), or at the start
                    let at = e.location.as_deref().unwrap();
                    assert!(["A", "B", "__start__"].contains(&at), "{at}");
                    held.insert(lot, (e.t, at));
                }
                EventKind::Retrieve => {
                    let (t0, at) = held.remove(lot).expect("held before");
                    assert_eq!(e.location.as_deref(), Some(at));
                    assert!((e.value.unwrap() - (e.t - t0)).abs() < 1e-9);
                }
                _ => {}
            }
            let (a, b) = (waiting.get("A").copied().unwrap_or(0), waiting.get("B").copied().unwrap_or(0));
            assert!(a <= 2 && b <= 1, "A {a}, B {b} lots waiting at t = {}", e.t);
        }
        // never to a stocker
        assert!(moving.values().all(|at| ["A", "B"].contains(at)), "{moving:?}");
        // the bottleneck keeps running
        let plain = simulate(None, 0, vehicles).unwrap();
        let (a, b) = (count(&plain, EventKind::LotShip) as f64, count(&events, EventKind::LotShip) as f64);
        assert!((a - b).abs() <= 0.03 * a, "shipped {a} without, {b} held at origin");
    }
}

#[test]
fn a_full_port_blocks_its_tool_until_the_line_jams() {
    for vehicles in [false, true] {
        // A -> B -> A with one place per tool in each bay and one on each
        // port: tools block, and at last A's lots wait for B and B's for A
        let ports = |n| {
            Some({
                let mut v = at_origin(1).unwrap();
                v.port_lots = n;
                v
            })
        };
        let (events, done) = simulate_until(ports(1), 0, vehicles);
        match done {
            Err(SimError::PortDeadlock { groups, t_min }) => {
                assert_eq!(groups, ["A", "B"]);
                assert!(t_min > 60.0 && events.last().is_some_and(|e| e.t <= t_min), "{t_min}");
            }
            other => panic!("{other:?}"),
        }
        // per tool: lots held on its port, and whether it is blocked
        let mut on_port: HashMap<&str, i32> = HashMap::new();
        let mut port_of: HashMap<&str, &str> = HashMap::new();
        let mut last_tool: HashMap<&str, &str> = HashMap::new();
        let mut state: HashMap<&str, &str> = HashMap::new();
        let mut blocked = 0;
        for e in &events {
            let lot = e.lot_id.as_deref().unwrap_or("");
            match e.kind {
                EventKind::TrackOut => drop(last_tool.insert(lot, e.tool_id.as_deref().unwrap())),
                EventKind::Store if e.location.as_deref() != Some("__start__") => {
                    let tool = last_tool[lot];
                    *on_port.entry(tool).or_default() += 1;
                    port_of.insert(lot, tool);
                }
                EventKind::Retrieve => {
                    if let Some(tool) = port_of.remove(lot) {
                        *on_port.entry(tool).or_default() -= 1;
                    }
                }
                EventKind::ToolState => {
                    let (tool, s) = (e.tool_id.as_deref().unwrap(), e.state.as_deref().unwrap());
                    if s == "BLOCKED" {
                        blocked += 1;
                        assert!(on_port[tool] >= 1, "{tool} blocked with an empty port");
                    }
                    state.insert(tool, s);
                }
                EventKind::TrackIn => {
                    let tool = e.tool_id.as_deref().unwrap();
                    assert_ne!(state.get(tool), Some(&"BLOCKED"), "{tool} started while blocked at {}", e.t);
                    assert_eq!(on_port.get(tool).copied().unwrap_or(0), 0, "{tool} started with a full port");
                }
                _ => {}
            }
        }
        assert!(blocked >= 3, "{blocked} blocks");
        // at the end every tool is blocked
        assert!(["A-01", "A-02", "B-01"].iter().all(|t| state.get(t) == Some(&"BLOCKED")), "{state:?}");
        // no limit: the same events as without port_lots
        assert_eq!(simulate(ports(0), 0, vehicles).unwrap(), simulate(at_origin(1), 0, vehicles).unwrap());
    }
    let issues = from_value::<BayBuffer>(json!({"lots_per_tool": 1, "port_lots": 1})).unwrap_err().to_string();
    assert!(issues.contains("needs hold_at_origin"), "{issues}");
}
