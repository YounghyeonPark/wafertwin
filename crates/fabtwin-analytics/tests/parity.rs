//! fabtwin-analytics against the Python reference: `kpis.json` text identical
//! on every case of scripts/parity/dump_fixtures.py, plus the KPI checks of
//! tests/test_e2e.py and tests/test_failures_sensors.py.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::OnceLock;

use fabtwin_analytics::{AnalyticsError, compute, to_json};
use fabtwin_core::*;
use fabtwin_sensors::{Context, Sampling, for_each_reading, tool_equipment};
use fabtwin_sim::{SimInput, run};
use serde::de::DeserializeOwned;
use serde_json::Value;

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
    spec: Value,
    products: Vec<ProductSpec>,
    routes: BTreeMap<String, Route>,
    equipment: BTreeMap<String, EquipmentType>,
    groups: Vec<ToolGroup>,
    layout: Layout,
    empty: Layout,
    amhs: AmhsGraph,
    fixture: Value,
}

fn world() -> &'static World {
    static W: OnceLock<World> = OnceLock::new();
    W.get_or_init(|| {
        let spec = read(root().join("examples/minifab/fabspec.json"));
        let fixture = read(root().join("crates/fabtwin-analytics/tests/fixtures/python.json"));
        World {
            products: list(&spec["products"]),
            routes: list::<Route>(&spec["routes"]).into_iter().map(|r| (r.id.clone(), r)).collect(),
            equipment: list::<EquipmentType>(&spec["equipment"]).into_iter().map(|e| (e.id.clone(), e)).collect(),
            groups: list(&fixture["groups"]),
            layout: from_value(fixture["layout"].clone()).unwrap(),
            empty: from_value(serde_json::json!({"id": "empty", "site_id": "s", "bays": [], "placements": []}))
                .unwrap(),
            amhs: from_value(fixture["amhs"].clone()).unwrap(),
            spec,
            fixture,
        }
    })
}

impl World {
    fn sim(&self, name: &str) -> (Vec<SimEvent>, &Layout) {
        let r = &self.fixture["sim_runs"][name];
        let scenario: Scenario = from_value(r["scenario"].clone()).unwrap();
        let mut groups = self.groups.clone();
        if let Some(rule) = r["dispatch_rule"].as_str() {
            groups.iter_mut().for_each(|g| g.dispatch_rule = rule.into());
        }
        let layout = if r["layout"] == "minifab" { &self.layout } else { &self.empty };
        let mut registry = Registry::new();
        fabtwin_sim::dispatch::register(&mut registry);
        let input = SimInput {
            products: &self.products,
            routes: &self.routes,
            tool_groups: &groups,
            layout,
            scenario: &scenario,
            amhs: r["amhs"].as_bool().unwrap().then_some(&self.amhs),
            equipment: &self.equipment,
        };
        (run(input, &registry).unwrap(), layout)
    }

    /// run.py: sensor alarms merged into the events, sorted stably by time.
    fn with_alarms(&self, mut events: Vec<SimEvent>) -> Vec<SimEvent> {
        let tools = tool_equipment(&self.layout, &self.groups, &self.equipment);
        let routes: Vec<Route> = list(&self.spec["routes"]);
        let recipes = list::<Recipe>(&self.spec["recipes"]).into_iter().map(|r| (r.id.clone(), r)).collect();
        let ctx = Context::new(&routes, recipes, list(&self.spec["tool_settings"]));
        let alarms = for_each_reading(&events, &tools, &Sampling::default(), &ctx, |_| Ok(())).unwrap();
        events.extend(alarms);
        events.sort_by(|a, b| a.t.total_cmp(&b.t));
        events
    }
}

fn group_map(layout: &Layout) -> BTreeMap<String, String> {
    layout.placements.iter().map(|p| (p.tool_id.clone(), p.tool_group.clone())).collect()
}

#[test]
fn kpis_json_matches_python() {
    let w = world();
    for case in w.fixture["cases"].as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        let (events, layout) = match case["sim_run"].as_str() {
            Some(run) => {
                let (ev, layout) = w.sim(run);
                (if case["alarms"] == true { w.with_alarms(ev) } else { ev }, Some(layout))
            }
            None => (list(&case["events"]), None),
        };
        let map: Option<BTreeMap<String, String>> = match &case["mapping"] {
            Value::String(s) if s == "layout" => Some(group_map(layout.unwrap())),
            Value::String(s) if s == "id" => None,
            Value::Object(m) => Some(m.iter().map(|(k, v)| (k.clone(), v.as_str().unwrap().into())).collect()),
            other => panic!("{name}: mapping {other}"),
        };
        let kpis = compute(&events, map.as_ref()).unwrap();
        assert_eq!(to_json(&kpis), case["kpis"].as_str().unwrap(), "{name}");
    }
}

#[test]
fn the_example_kpis_json_is_reproduced() {
    let w = world();
    let path = root().join("examples/minifab/out/kpis.json");
    let Ok(want) = std::fs::read_to_string(&path) else {
        eprintln!("skipped: run examples/minifab/run.py for {}", path.display());
        return;
    };
    let want = want.replace("\r\n", "\n"); // Path.write_text translates newlines on Windows
    let events = w.with_alarms(w.sim("minifab-14d").0);
    assert_eq!(to_json(&compute(&events, Some(&group_map(&w.layout))).unwrap()), want);
}

#[test]
fn kpis_are_consistent() {
    let w = world();
    for run in ["minifab-14d", "seed3-10d"] {
        let (events, layout) = w.sim(run);
        let k = compute(&events, Some(&group_map(layout))).unwrap();
        assert!(k.lots_shipped > 0);
        assert_eq!(k.lots_released as i64, k.lots_shipped as i64 + k.wip_end);
        assert!(k.groups.iter().all(|g| (0.0..=1.0).contains(&g.utilization) && (0.0..=1.0).contains(&g.availability)));
        let fails = events.iter().filter(|e| e.kind == EventKind::Failure).count();
        assert_eq!(k.groups.iter().map(|g| g.failures).sum::<usize>(), fails);
    }
}

#[test]
fn unknown_tool_is_an_error() {
    let mut e = SimEvent::new(0.0, EventKind::ToolState);
    e.tool_id = Some("X-1".into());
    e.state = Some("IDLE".into());
    let map = BTreeMap::from([("Y-1".to_string(), "Y".to_string())]);
    assert!(matches!(compute(&[e.clone()], Some(&map)), Err(AnalyticsError::UnknownTool(t)) if t == "X-1"));
    assert_eq!(compute(&[e], None).unwrap().groups[0].tool_group, "X");
}
