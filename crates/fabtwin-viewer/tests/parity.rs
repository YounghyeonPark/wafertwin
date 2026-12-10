//! fabtwin-viewer against the Python reference: `scene.json` identical byte
//! for byte (fixtures from scripts/parity/dump_fixtures.py).

use std::collections::BTreeMap;
use std::path::PathBuf;

use fabtwin_core::plugins::ExportContext;
use fabtwin_core::*;
use fabtwin_sim::{SimInput, run};
use fabtwin_viewer::{WebViewer, register, scene, scene_json};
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
    empty: Layout,
    amhs: AmhsGraph,
    fixture: Value,
}

fn world() -> World {
    let spec = read(root().join("examples/minifab/fabspec.json"));
    let fixture = read(root().join("crates/fabtwin-viewer/tests/fixtures/python.json"));
    World {
        products: list(&spec["products"]),
        routes: list::<Route>(&spec["routes"]).into_iter().map(|r| (r.id.clone(), r)).collect(),
        equipment: list::<EquipmentType>(&spec["equipment"]).into_iter().map(|e| (e.id.clone(), e)).collect(),
        groups: list(&fixture["groups"]),
        layout: from_value(fixture["layout"].clone()).unwrap(),
        empty: from_value(serde_json::json!({"id": "empty", "site_id": "s", "bays": [], "placements": []})).unwrap(),
        amhs: from_value(fixture["amhs"].clone()).unwrap(),
        fixture,
    }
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
}

static NONE: BTreeMap<String, EquipmentType> = BTreeMap::new();

#[test]
fn scene_json_matches_python() {
    let w = world();
    for case in w.fixture["cases"].as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        let (events, layout) = w.sim(case["sim_run"].as_str().unwrap());
        let ctx = ExportContext {
            equipment: if case["equipment"] == true { &w.equipment } else { &NONE },
            amhs: (case["amhs"] == true).then_some(&w.amhs),
        };
        let text = scene_json(layout, &events, &ctx);
        assert_eq!(text.len() as u64, case["bytes"].as_u64().unwrap(), "{name}: length");
        let sha: String = Sha256::digest(text.as_bytes()).iter().map(|b| format!("{b:02x}")).collect();
        if sha != case["sha256"] {
            let _ = std::fs::write(root().join(format!("target/parity/scene-{name}.rust.json")), &text);
            let py =
                std::fs::read_to_string(root().join(format!("target/parity/scene-{name}.json"))).unwrap_or_default();
            let at = py.bytes().zip(text.bytes()).position(|(a, b)| a != b).unwrap_or(0);
            let ctx = |s: &str| s.get(at.saturating_sub(60)..(at + 60).min(s.len())).unwrap_or("").to_string();
            panic!("{name}: scene differs at byte {at}\n  python: {}\n  rust:   {}", ctx(&py), ctx(&text));
        }
    }
}

#[test]
fn the_example_scene_json_is_reproduced() {
    let w = world();
    let path = root().join("examples/minifab/out/scene.json");
    let Ok(want) = std::fs::read_to_string(&path) else {
        eprintln!("skipped: run examples/minifab/run.py for {}", path.display());
        return;
    };
    let (events, layout) = w.sim("minifab-14d");
    let dir = tempfile::tempdir().unwrap();
    let ctx = ExportContext { equipment: &w.equipment, amhs: Some(&w.amhs) };
    let mut registry = Registry::new();
    register(&mut registry);
    let viewer = registry.viewers.get(WebViewer::NAME).unwrap();
    let out = viewer.export(layout, &events, &dir.path().join("out"), &ctx).unwrap();
    assert_eq!(std::fs::read_to_string(out).unwrap(), want);
}

#[test]
fn moves_connect_bay_centers_and_states_cover_every_tool() {
    let w = world();
    let (events, layout) = w.sim("lifo-5d");
    let s = scene(layout, &events, &ExportContext::default());
    let centers: Vec<f64> = layout.bays.iter().map(|b| b.x_m + b.width_m / 2.0).collect();
    assert!(!s.moves.is_empty());
    assert!(s.moves.iter().all(|m| m[0] <= m[1] && centers.contains(&m[2]) && centers.contains(&m[4])));
    let tools: std::collections::BTreeSet<_> = s.states.iter().filter_map(|st| st.1).collect();
    assert_eq!(tools.len(), layout.placements.len());
    assert!(s.rails.is_empty() && s.tools.iter().all(|t| (t.w, t.d, t.h) == (3.0, 2.0, 2.5)));
}
