//! Parity with wafertwin.amhs (frozen fixtures, tag `python-reference-final`),
//! plus the connectivity check of tests/test_e2e.py.

use serde_json::Value;
use wafertwin_amhs::*;
use wafertwin_core::{Layout, from_value};

fn fixture() -> Value {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/python.json");
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

#[test]
fn loop_matches_python() {
    let fx = fixture();
    let layout: Layout = from_value(fx["layout"].clone()).unwrap();
    assert_eq!(serde_json::to_value(build_loop(&layout, 3.0, 10)).unwrap(), fx["graph"]);
    assert_eq!(serde_json::to_value(build_loop(&layout, 5.5, 3)).unwrap(), fx["graph_fast"]);
    let empty = {
        let mut v = Layout::default();
        v.id = "empty".into();
        v.site_id = "s".into();
        v.bays = vec![];
        v.placements = vec![];
        v.issues = vec![];
        v
    };
    assert_eq!(serde_json::to_value(build_loop(&empty, 5.5, 3)).unwrap(), fx["empty_graph"]);
}

#[test]
fn travel_times_match_python_and_every_bay_is_reachable() {
    let fx = fixture();
    let layout: Layout = from_value(fx["layout"].clone()).unwrap();
    let graph = build_loop(&layout, 3.0, 10);
    let travel = fx["travel"].as_array().unwrap();
    assert_eq!(travel.len(), layout.bays.len().pow(2));
    for t in travel {
        let (a, b, want) = (t[0].as_str().unwrap(), t[1].as_str().unwrap(), t[2].as_f64().unwrap());
        let got = travel_time_min(&graph, a, b, HANDLING_MIN);
        assert!(got.is_finite(), "{a} -> {b} unreachable");
        assert_eq!(got.to_bits(), want.to_bits(), "{a} -> {b}: {got} vs python {want}");
    }
}

#[test]
fn unreachable_is_infinite() {
    let fx = fixture();
    let layout: Layout = from_value(fx["layout"].clone()).unwrap();
    let graph = build_loop(&layout, 3.0, 10);
    assert_eq!(shortest_path_m(&graph, "port-bay-ETCH", "nowhere"), f64::INFINITY);
}
