//! Parity with wafertwin.process (frozen fixtures, tag `python-reference-final`).

use serde_json::Value;
use wafertwin_core::{Route, from_value};
use wafertwin_process::*;

fn read(path: &str) -> Value {
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

#[test]
fn route_analysis_matches_python() {
    let spec = read(concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/minifab/fabspec.json"));
    let want = read(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/python.json"));
    let routes: Vec<Route> =
        spec["routes"].as_array().unwrap().iter().map(|r| from_value(r.clone()).unwrap()).collect();
    assert_eq!(routes.len(), want.as_array().unwrap().len());
    for (route, w) in routes.iter().zip(want.as_array().unwrap()) {
        assert_eq!(route.id, w["route"]);
        let used: Vec<&str> = w["tool_groups_used"].as_array().unwrap().iter().map(|v| v.as_str().unwrap()).collect();
        assert_eq!(tool_groups_used(route), used);
        let re: Vec<(&str, usize)> = w["reentrancy"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| (p[0].as_str().unwrap(), p[1].as_u64().unwrap() as usize))
            .collect();
        assert_eq!(reentrancy(route), re);
        assert_eq!(raw_process_time_min(route).to_bits(), w["raw_process_time_min"].as_f64().unwrap().to_bits());
    }
}
