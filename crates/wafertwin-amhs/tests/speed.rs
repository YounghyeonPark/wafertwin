//! Speed limits on rail segments.

use wafertwin_amhs::{build_loop, shortest_path_edges, shortest_path_m, travel_path_m, travel_time_min};
use wafertwin_core::{AmhsEdge, AmhsGraph, AmhsNode, Bay, Layout, NodeKind};

fn node(id: &str, x: f64) -> AmhsNode {
    {
        let mut v = AmhsNode::default();
        v.id = id.into();
        v.x_m = x;
        v.y_m = 0.0;
        v.kind = NodeKind::Junction;
        v.tool_id = None;
        v
    }
}

/// a -> b two ways: a short, slow curve-like path (10 m at 0.5 m/s) and a
/// longer fast one (30 m)
fn two_ways(limit: Option<f64>) -> AmhsGraph {
    {
        let mut v_ = AmhsGraph::default();
        v_.id = "g".into();
        v_.nodes = vec![node("port-a", 0.0), node("port-b", 10.0), node("m", 5.0)];
        v_.edges = vec![
            {
                let mut v = AmhsEdge::new("port-a", "port-b", 10.0);
                v.max_speed_m_s = limit;
                v
            },
            AmhsEdge::new("port-a", "m", 15.0),
            AmhsEdge::new("m", "port-b", 15.0),
        ];
        v_.vehicle_speed_m_s = 2.0;
        v_.vehicles = 1;
        v_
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
    let bay = |id: &str, x: f64| {
        let mut v = Bay::default();
        v.id = id.into();
        v.x_m = x;
        v.y_m = 0.0;
        v.width_m = 7.3;
        v.length_m = 13.1;
        v.faces = Default::default();
        v
    };
    let layout = {
        let mut v = Layout::default();
        v.id = "l".into();
        v.site_id = "s".into();
        v.bays = (0..6).map(|k| bay(&format!("B{k}"), 11.7 * f64::from(k))).collect();
        v.placements = vec![];
        v.issues = vec![];
        v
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
