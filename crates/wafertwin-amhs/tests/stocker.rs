//! A stocker on the loop.

use wafertwin_amhs::*;
use wafertwin_core::{AmhsGraph, Bay, Layout, NodeKind};

/// Bays A at x 0..10 and B at 100..110: front junctions at x 5 and 105.
fn rails() -> AmhsGraph {
    let bay = |id: &str, x: f64| {
        let mut v = Bay::default();
        v.id = id.into();
        v.x_m = x;
        v.y_m = 0.0;
        v.width_m = 10.0;
        v.length_m = 20.0;
        v.faces = Default::default();
        v
    };
    let layout = {
        let mut v = Layout::default();
        v.id = "l".into();
        v.site_id = "s".into();
        v.bays = vec![bay("A", 0.0), bay("B", 100.0)];
        v.placements = vec![];
        v.issues = vec![];
        v
    };
    build_loop(&layout, 1.0, 2)
}

/// Length of the whole loop: from A's junction once around.
fn loop_m(g: &AmhsGraph) -> f64 {
    shortest_path_m(g, "j-A", "j-B") + shortest_path_m(g, "j-B", "j-A")
}

#[test]
fn a_stocker_joins_the_loop_wherever_it_stands() {
    let g = rails();
    // 100 m front, 100 m back, 2 x 2 m between the legs
    assert_eq!(loop_m(&g), 204.0);
    for (x, longer) in [(-5.0, 20.0), (50.0, 0.0), (130.0, 50.0)] {
        let s = add_stocker(&g, "STK", x).unwrap();
        let port = s.nodes.iter().find(|n| n.id == "port-STK").unwrap();
        assert_eq!((port.kind, port.x_m, port.y_m), (NodeKind::Stocker, x, 0.0));
        assert_eq!(loop_m(&s), 204.0 + longer, "x {x}");
        // the stocker is a bay to routing: both ways reachable
        for bay in ["A", "B"] {
            assert!(travel_time_min(&s, "STK", bay, 1.0).is_finite());
            assert!(travel_time_min(&s, bay, "STK", 1.0).is_finite());
        }
        // the bays' own trips are as long as before when the stocker stands between them
        if longer == 0.0 {
            assert_eq!(travel_time_min(&s, "A", "B", 1.0), travel_time_min(&g, "A", "B", 1.0));
        }
    }
    // 5 m before A: from the stocker to A is 2 + 10 + 2 m
    let s = add_stocker(&g, "STK", -5.0).unwrap();
    assert_eq!(shortest_path_m(&s, "port-STK", "port-A"), 14.0);
}

#[test]
fn a_stocker_needs_a_loop_and_a_free_name() {
    let g = rails();
    let s = add_stocker(&g, "STK", -5.0).unwrap();
    assert_eq!(add_stocker(&s, "STK", 50.0), Err(StockerError::Exists("port-STK".into())));
    assert_eq!(add_stocker(&g, "A", 50.0), Err(StockerError::Exists("port-A".into())));
    let bare = {
        let mut v = AmhsGraph::default();
        v.id = "x".into();
        v.nodes = vec![];
        v.edges = vec![];
        v.vehicle_speed_m_s = 1.0;
        v.vehicles = 1;
        v
    };
    assert!(matches!(add_stocker(&bare, "STK", 0.0), Err(StockerError::NotALoop(_))));
    // two stockers
    let two = add_stocker(&s, "STK2", 130.0).unwrap();
    assert_eq!(two.nodes.iter().filter(|n| n.kind == NodeKind::Stocker).count(), 2);
    assert_eq!(loop_m(&two), 204.0 + 20.0 + 50.0);
}
