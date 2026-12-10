//! fabtwin-sim against the Python reference: identical event streams
//! (frozen fixtures, tag `python-reference-final`), plus the behaviour
//! checks of tests/test_e2e.py and tests/test_failures_sensors.py.

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;

use fabtwin_core::*;
use fabtwin_sim::{SimError, SimInput, run};
use serde::de::DeserializeOwned;
use serde_json::Value;
use sha2::{Digest, Sha256};

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn read(path: PathBuf) -> Value {
    serde_json::from_str(&std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))).unwrap()
}

fn list<T: DeserializeOwned + Validate>(v: &Value) -> Vec<T> {
    v.as_array().unwrap().iter().map(|x| from_value(x.clone()).unwrap()).collect()
}

struct World {
    products: Vec<ProductSpec>,
    routes: BTreeMap<String, Route>,
    equipment: BTreeMap<String, EquipmentType>,
    groups: Vec<ToolGroup>,
    layout: Layout,
    amhs: AmhsGraph,
    fixture: Value,
}

fn world() -> World {
    let spec = read(root().join("examples/minifab/fabspec.json"));
    let fixture = read(root().join("crates/fabtwin-sim/tests/fixtures/python.json"));
    World {
        products: list(&spec["products"]),
        routes: list::<Route>(&spec["routes"]).into_iter().map(|r| (r.id.clone(), r)).collect(),
        equipment: list::<EquipmentType>(&spec["equipment"]).into_iter().map(|e| (e.id.clone(), e)).collect(),
        groups: list(&fixture["groups"]),
        layout: from_value(fixture["layout"].clone()).unwrap(),
        amhs: from_value(fixture["amhs"].clone()).unwrap(),
        fixture,
    }
}

fn registry() -> Registry {
    let mut r = Registry::new();
    fabtwin_sim::dispatch::register(&mut r);
    r
}

impl World {
    fn run(&self, scenario: &Scenario) -> Vec<SimEvent> {
        let input = SimInput {
            products: &self.products,
            routes: &self.routes,
            tool_groups: &self.groups,
            layout: &self.layout,
            scenario,
            amhs: Some(&self.amhs),
            equipment: &self.equipment,
        };
        run(input, &registry()).unwrap()
    }
}

fn jsonl(events: &[SimEvent]) -> String {
    events.iter().map(|e| serde_json::to_string(e).unwrap() + "\n").collect()
}

/// On a mismatch, point at the first differing line of Python's full output.
fn explain_mismatch(name: &str, ours: &str) -> String {
    let theirs = root().join(format!("target/parity/sim-{name}.jsonl"));
    let mine = root().join(format!("target/parity/sim-{name}.rust.jsonl"));
    let _ = std::fs::write(&mine, ours);
    match std::fs::read_to_string(&theirs) {
        Ok(py) => {
            let first = py.lines().zip(ours.lines()).position(|(a, b)| a != b);
            match first {
                Some(i) => format!(
                    "first difference at line {}:\n python: {}\n rust:   {}",
                    i + 1,
                    py.lines().nth(i).unwrap(),
                    ours.lines().nth(i).unwrap()
                ),
                None => format!(
                    "one stream is a prefix of the other ({} vs {} lines)",
                    py.lines().count(),
                    ours.lines().count()
                ),
            }
        }
        Err(_) => {
            format!("run dump_fixtures.py at tag python-reference-final to get {} for a line diff", theirs.display())
        }
    }
}

#[test]
fn event_streams_match_python() {
    let w = world();
    let reg = registry();
    let empty = Layout { id: "empty".into(), site_id: "s".into(), bays: vec![], placements: vec![], issues: vec![] };
    for case in w.fixture["runs"].as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        let scenario: Scenario = from_value(case["scenario"].clone()).unwrap();
        let groups: Vec<ToolGroup> = match case["dispatch_rule"].as_str() {
            Some(rule) => w.groups.iter().map(|g| ToolGroup { dispatch_rule: rule.into(), ..g.clone() }).collect(),
            None => w.groups.clone(),
        };
        let input = SimInput {
            products: &w.products,
            routes: &w.routes,
            tool_groups: &groups,
            layout: if case["layout"] == "empty" { &empty } else { &w.layout },
            scenario: &scenario,
            amhs: case["amhs"].as_bool().unwrap().then_some(&w.amhs),
            equipment: &w.equipment,
        };
        let events = run(input, &reg).unwrap();
        let text = jsonl(&events);
        let digest = format!("{:x}", Sha256::digest(text.as_bytes()));
        if digest != case["sha256"].as_str().unwrap() {
            panic!("{name}: {} events vs python {}; {}", events.len(), case["events"], explain_mismatch(name, &text));
        }
    }
}

#[test]
fn failures_happen_and_can_be_switched_off() {
    let w = world();
    let on = w.run(&Scenario { horizon_h: 240.0, ..Scenario::new("t") });
    assert!(on.iter().any(|e| e.kind == EventKind::Failure));
    let off = w.run(&Scenario { horizon_h: 240.0, failures: false, ..Scenario::new("t") });
    assert!(!off.iter().any(|e| matches!(e.kind, EventKind::Failure | EventKind::Repair)));
}

/// Regression: past 2^19 min the batch timeout rounded back onto the current
/// time and the Python reference loops forever; a year must finish.
#[test]
fn a_year_terminates_past_the_float_spacing_step() {
    let w = world();
    let events = w.run(&Scenario { horizon_h: 365.0 * 24.0, ..Scenario::new("t") });
    let last = events.last().unwrap().t;
    assert!(last > f64::from(1 << 19) && last <= 365.0 * 24.0 * 60.0);
}

#[test]
fn simulation_is_reproducible() {
    let w = world();
    let breakdowns = |seed| -> Vec<(u64, EventKind, Option<String>)> {
        w.run(&Scenario { horizon_h: 240.0, seed, ..Scenario::new("t") })
            .into_iter()
            .filter(|e| matches!(e.kind, EventKind::Failure | EventKind::Repair))
            .map(|e| (e.t.to_bits(), e.kind, e.tool_id))
            .collect()
    };
    let (a, b, c) = (breakdowns(7), breakdowns(7), breakdowns(8));
    assert!(a == b && a != c);
}

#[test]
fn no_work_on_a_down_tool_and_lots_are_conserved() {
    let w = world();
    let events = w.run(&Scenario { horizon_h: 240.0, seed: 3, ..Scenario::new("t") });
    let mut down: HashMap<String, f64> = HashMap::new();
    let (mut released, mut shipped) = (0, 0);
    for e in &events {
        let tool = e.tool_id.clone().unwrap_or_default();
        match e.kind {
            EventKind::Failure => {
                down.insert(tool, e.t);
            }
            EventKind::Repair => {
                down.remove(&tool);
            }
            EventKind::TrackIn | EventKind::TrackOut => {
                assert!(!down.contains_key(&tool), "{:?} on {tool} while it was down", e.kind)
            }
            EventKind::LotRelease => released += 1,
            EventKind::LotShip => shipped += 1,
            _ => {}
        }
    }
    assert!(shipped > 0 && shipped <= released);
    assert!(events.windows(2).all(|p| p[0].t <= p[1].t), "events out of time order");
}

#[test]
fn unknown_dispatch_rule_and_route_are_errors() {
    let w = world();
    let scenario = Scenario::new("t");
    let mut groups = w.groups.clone();
    groups[0].dispatch_rule = "nope".into();
    let input = SimInput {
        products: &w.products,
        routes: &w.routes,
        tool_groups: &groups,
        layout: &w.layout,
        scenario: &scenario,
        amhs: None,
        equipment: &w.equipment,
    };
    assert!(matches!(run(input, &registry()), Err(SimError::Dispatcher(_))));
    let no_routes = BTreeMap::new();
    let input = SimInput { routes: &no_routes, tool_groups: &w.groups, ..input };
    assert!(matches!(run(input, &registry()), Err(SimError::UnknownRoute { .. })));
}

#[test]
fn dispatchers_are_registered() {
    let r = registry();
    assert_eq!(r.dispatchers.names().collect::<Vec<_>>(), ["fifo", "lifo"]);
}
