//! Simulator timing on the minifab: `cargo run --release -p wafertwin-sim --example bench [days...]`.
//! Uses the parity fixture's tool groups, layout and AMHS graph.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Instant;

use serde_json::Value;
use wafertwin_core::*;
use wafertwin_sim::{SimInput, run};

fn read(path: PathBuf) -> Value {
    serde_json::from_str(&std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))).unwrap()
}

fn list<T: serde::de::DeserializeOwned + Validate>(v: &Value) -> Vec<T> {
    v.as_array().unwrap().iter().map(|x| from_value(x.clone()).unwrap()).collect()
}

fn main() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let spec = read(root.join("examples/minifab/fabspec.json"));
    let fixture = read(root.join("crates/wafertwin-sim/tests/fixtures/python.json"));
    let products: Vec<ProductSpec> = list(&spec["products"]);
    let routes: BTreeMap<String, Route> =
        list::<Route>(&spec["routes"]).into_iter().map(|r| (r.id.clone(), r)).collect();
    let equipment: BTreeMap<String, EquipmentType> =
        list::<EquipmentType>(&spec["equipment"]).into_iter().map(|e| (e.id.clone(), e)).collect();
    let groups: Vec<ToolGroup> = list(&fixture["groups"]);
    let layout: Layout = from_value(fixture["layout"].clone()).unwrap();
    let amhs: AmhsGraph = from_value(fixture["amhs"].clone()).unwrap();
    let mut registry = Registry::new();
    wafertwin_sim::dispatch::register(&mut registry);

    let args: Vec<f64> = std::env::args().skip(1).map(|a| a.parse().expect("days")).collect();
    let days = if args.is_empty() { vec![14.0, 60.0] } else { args };
    for d in days {
        let mut scenario = Scenario::new("bench");
        scenario.horizon_h = d * 24.0;
        let input = SimInput {
            products: &products,
            routes: &routes,
            tool_groups: &groups,
            layout: &layout,
            scenario: &scenario,
            amhs: Some(&amhs),
            equipment: &equipment,
            recipes: &BTreeMap::new(),
        };
        let t = Instant::now();
        let events = run(input, &registry).unwrap();
        println!("rust {d}d: {:.3} s, {} events", t.elapsed().as_secs_f64(), events.len());
    }
}
