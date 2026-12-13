//! Speed limits on rail segments.

use wafertwin_amhs::{build_loop, shortest_path_edges, shortest_path_m, travel_path_m, travel_time_min};
use wafertwin_core::{AmhsEdge, AmhsGraph, AmhsNode, Bay, Layout, NodeKind};

fn node(id: &str, x: f64) -> AmhsNode {
    AmhsNode { id: id.into(), x_m: x, y_m: 0.0, kind: NodeKind::Junction, tool_id: None }
}

/// a -> b two ways: a short, slow curve-like path (10 m at 0.5 m/s) and a
/// longer fast one (30 m)
fn two_ways(limit: Option<f64>) -> AmhsGraph {
    AmhsGraph {
        id: "g".into(),
        nodes: vec![node("port-a", 0.0), node("port-b", 10.0), node("m", 5.0)],
        edges: vec![
            AmhsEdge { max_speed_m_s: limit, ..AmhsEdge::new("port-a", "port-b", 10.0) },
            AmhsEdge::new("port-a", "m", 15.0),
            AmhsEdge::new("m", "port-b", 15.0),
        ],
        vehicle_speed_m_s: 2.0,
        vehicles: 1,
    }
}

#[test]
fn a_slow_segment_counts_longer_and_can_be_avoided() {
    let slow = two_ways(Some(0.5));
    assert_eq!(shortest_path_m(&slow, "port-a", "port-b"), 10.0, "the physical length");
    // 10 m at 0.5 m/s = 40 m at 2 m/s: the 30 m way is faster
    assert_eq!(travel_path_m(&slow, "port-a", "port-b"), 30.0);
    assert_eq!(shortest_path_edges(&slow, "port-a", "port-b"), Some(vec![1, 2]));
    assert_eq!(travel_time_min(&slow, "a", "b", 0.0), 30.0 / 2.0 / 60.0);
    // a limit above the vehicle speed changes nothing
    let fast = two_ways(Some(3.0));
    assert_eq!(travel_path_m(&fast, "port-a", "port-b"), 10.0);
    assert_eq!(shortest_path_edges(&fast, "port-a", "port-b"), Some(vec![0]));
}

#[test]
fn without_limits_travel_equals_the_shortest_path_to_the_bit() {
    let bay = |id: &str, x: f64| Bay {
        id: id.into(),
        x_m: x,
        y_m: 0.0,
        width_m: 7.3,
        length_m: 13.1,
        faces: Default::default(),
    };
    let layout = Layout {
        id: "l".into(),
        site_id: "s".into(),
        bays: (0..6).map(|k| bay(&format!("B{k}"), 11.7 * f64::from(k))).collect(),
        placements: vec![],
        issues: vec![],
    };
    let g = build_loop(&layout, 1.3, 2);
    for a in &layout.bays {
        for b in &layout.bays {
            let (pa, pb) = (format!("port-{}", a.id), format!("port-{}", b.id));
            assert_eq!(travel_path_m(&g, &pa, &pb).to_bits(), shortest_path_m(&g, &pa, &pb).to_bits());
        }
    }
    let json = serde_json::to_string(&g).unwrap();
    assert!(!json.contains("max_speed_m_s"), "no key without a limit");
}
