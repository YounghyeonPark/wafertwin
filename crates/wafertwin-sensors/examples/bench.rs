//! Sensor synthesis timing on the minifab: `cargo run --release -p wafertwin-sensors --example bench`.
//! Simulates 14 days, then writes the example's two CSVs to memory.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Instant;

use serde_json::Value;
use wafertwin_core::*;
use wafertwin_sensors::{Context, Sampling, tool_equipment, write_csv_to};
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
    let fixture = read(root.join("crates/wafertwin-sensors/tests/fixtures/python.json"));
    let products: Vec<ProductSpec> = list(&spec["products"]);
    let route_list: Vec<Route> = list(&spec["routes"]);
    let routes: BTreeMap<String, Route> = route_list.iter().map(|r| (r.id.clone(), r.clone())).collect();
    let equipment: BTreeMap<String, EquipmentType> =
        list::<EquipmentType>(&spec["equipment"]).into_iter().map(|e| (e.id.clone(), e)).collect();
    let recipes: BTreeMap<String, Recipe> =
        list::<Recipe>(&spec["recipes"]).into_iter().map(|r| (r.id.clone(), r)).collect();
    let groups: Vec<ToolGroup> = list(&fixture["groups"]);
    let layout: Layout = from_value(fixture["layout"].clone()).unwrap();
    let amhs: AmhsGraph = from_value(fixture["amhs"].clone()).unwrap();
    let mut registry = Registry::new();
    wafertwin_sim::dispatch::register(&mut registry);
    let scenario = {
        let mut v = Scenario::new("bench");
        v.horizon_h = 14.0 * 24.0;
        v
    };
    let input = {
        let mut v = SimInput::new(&products, &routes, &groups, &layout, &scenario, &equipment);
        v.amhs = Some(&amhs);
        v
    };
    let events = run(input, &registry).unwrap();
    let tools = tool_equipment(&layout, &groups, &equipment);
    let ctx = Context::new(&route_list, recipes, list(&spec["tool_settings"]));
    let windows = [
        ("sensors.csv", {
            let mut v = Sampling::default();
            v.period_min = 5.0;
            v
        }),
        ("sensors_trace.csv", {
            let mut v = Sampling::default();
            v.period_min = 0.1;
            v.start_min = 5760.0;
            v.end_min = Some(6120.0);
            v
        }),
    ];
    for (name, sampling) in windows {
        let mut out = Vec::with_capacity(16 << 20);
        let t = Instant::now();
        let (n, alarms) = write_csv_to(&mut out, &events, &tools, &sampling, &ctx).unwrap();
        let dt = t.elapsed().as_secs_f64();
        println!("rust {name}: {dt:.3} s, {n} rows, {} alarms, {} MB", alarms.len(), out.len() >> 20);
    }
}
