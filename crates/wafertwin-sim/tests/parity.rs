//! wafertwin-sim against the Python reference (frozen fixtures, tag
//! `python-reference-final`) and its own golden streams, plus the behaviour
//! checks of tests/test_e2e.py and tests/test_failures_sensors.py.
//!
//! Until stage 8c the streams were identical to Python's bit for bit. Since
//! the switch to the pure-Rust `libm` (ADR 0005) some times differ in the last
//! bit (measured 2026-12-10 on all 8 runs: same events in the same order, times
//! within 2 ulp). So each run keeps the reference's event count and kinds
//! exactly, and its bytes are pinned by `tests/fixtures/golden.json`
//! (SHA-256 of the JSONL; rewrite with `WAFERTWIN_BLESS=1 cargo test -p wafertwin-sim`).

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;

use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use wafertwin_core::*;
use wafertwin_sim::{SimError, SimInput, run};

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
    let fixture = read(root().join("crates/wafertwin-sim/tests/fixtures/python.json"));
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
    wafertwin_sim::dispatch::register(&mut r);
    r
}

impl World {
    fn run(&self, scenario: &Scenario) -> Vec<SimEvent> {
        let input = {
            let mut v =
                SimInput::new(&self.products, &self.routes, &self.groups, &self.layout, scenario, &self.equipment);
            v.amhs = Some(&self.amhs);
            v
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
fn event_streams_keep_python_structure_and_match_golden() {
    let w = world();
    let reg = registry();
    let golden_path = root().join("crates/wafertwin-sim/tests/fixtures/golden.json");
    let bless = std::env::var_os("WAFERTWIN_BLESS").is_some();
    let golden = if bless { json!({}) } else { read(golden_path.clone()) };
    let mut blessed = serde_json::Map::new();
    let empty = {
        let mut v = Layout::default();
        v.id = "empty".into();
        v.site_id = "s".into();
        v.bays = vec![];
        v.placements = vec![];
        v.issues = vec![];
        v
    };
    for case in w.fixture["runs"].as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        let scenario: Scenario = from_value(case["scenario"].clone()).unwrap();
        let groups: Vec<ToolGroup> = match case["dispatch_rule"].as_str() {
            Some(rule) => w
                .groups
                .iter()
                .map(|g| {
                    let mut v = g.clone();
                    v.dispatch_rule = rule.into();
                    v
                })
                .collect(),
            None => w.groups.clone(),
        };
        let input = {
            let mut v = SimInput::new(
                &w.products,
                &w.routes,
                &groups,
                if case["layout"] == "empty" { &empty } else { &w.layout },
                &scenario,
                &w.equipment,
            );
            v.amhs = case["amhs"].as_bool().unwrap().then_some(&w.amhs);
            v
        };
        let events = run(input, &reg).unwrap();
        let mut kinds: BTreeMap<String, u64> = BTreeMap::new();
        for e in &events {
            *kinds.entry(e.kind.to_string()).or_default() += 1;
        }
        let want: BTreeMap<String, u64> = serde_json::from_value(case["kinds"].clone()).unwrap();
        assert_eq!((events.len() as u64, &kinds), (case["events"].as_u64().unwrap(), &want), "{name}: event counts");
        let text = jsonl(&events);
        let digest = format!("{:x}", Sha256::digest(text.as_bytes()));
        if !bless && golden[name] != digest.as_str() {
            panic!("{name}: stream differs from golden.json; vs python: {}", explain_mismatch(name, &text));
        }
        blessed.insert(name.into(), json!(digest));
    }
    if bless {
        std::fs::write(&golden_path, serde_json::to_string_pretty(&blessed).unwrap() + "\n").unwrap();
    }
}

#[test]
fn failures_happen_and_can_be_switched_off() {
    let w = world();
    let on = w.run(&{
        let mut v = Scenario::new("t");
        v.horizon_h = 240.0;
        v
    });
    assert!(on.iter().any(|e| e.kind == EventKind::Failure));
    let off = w.run(&{
        let mut v = Scenario::new("t");
        v.horizon_h = 240.0;
        v.failures = false;
        v
    });
    assert!(!off.iter().any(|e| matches!(e.kind, EventKind::Failure | EventKind::Repair)));
}

/// Regression: past 2^19 min the batch timeout rounded back onto the current
/// time and the Python reference loops forever; a year must finish.
#[test]
fn a_year_terminates_past_the_float_spacing_step() {
    let w = world();
    let events = w.run(&{
        let mut v = Scenario::new("t");
        v.horizon_h = 365.0 * 24.0;
        v
    });
    let last = events.last().unwrap().t;
    assert!(last > f64::from(1 << 19) && last <= 365.0 * 24.0 * 60.0);
}

#[test]
fn simulation_is_reproducible() {
    let w = world();
    let breakdowns = |seed| -> Vec<(u64, EventKind, Option<String>)> {
        w.run(&{
            let mut v = Scenario::new("t");
            v.horizon_h = 240.0;
            v.seed = seed;
            v
        })
        .into_iter()
        .filter(|e| matches!(e.kind, EventKind::Failure | EventKind::Repair))
        .map(|e| (e.t.to_bits(), e.kind, e.tool_id.map(|t| t.to_string())))
        .collect()
    };
    let (a, b, c) = (breakdowns(7), breakdowns(7), breakdowns(8));
    assert!(a == b && a != c);
}

#[test]
fn no_work_on_a_down_tool_and_lots_are_conserved() {
    let w = world();
    let events = w.run(&{
        let mut v = Scenario::new("t");
        v.horizon_h = 240.0;
        v.seed = 3;
        v
    });
    let mut down: HashMap<String, f64> = HashMap::new();
    let (mut released, mut shipped) = (0, 0);
    for e in &events {
        let tool = e.tool_id.as_deref().unwrap_or_default().to_string();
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
    let input = SimInput::new(&w.products, &w.routes, &groups, &w.layout, &scenario, &w.equipment);
    assert!(matches!(run(input, &registry()), Err(SimError::Dispatcher(_))));
    let no_routes = BTreeMap::new();
    let input = {
        let mut v = input;
        v.routes = &no_routes;
        v.tool_groups = &w.groups;
        v
    };
    assert!(matches!(run(input, &registry()), Err(SimError::UnknownRoute { .. })));
}

#[test]
fn dispatchers_are_registered() {
    let r = registry();
    let mut want = wafertwin_sim::dispatch::BUILT_IN.to_vec();
    want.sort_unstable();
    assert_eq!(r.dispatchers.names().collect::<Vec<_>>(), want);
}
