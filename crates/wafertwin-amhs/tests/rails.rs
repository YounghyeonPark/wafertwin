//! Networks from drawn rails, and intrabay rails.

use std::collections::BTreeMap;

use wafertwin_amhs::*;
use wafertwin_core::{Bay, Layout, NodeKind, Placement, ToolGroup};

fn port(id: &str, x: f64, y: f64) -> RailPort {
    RailPort { id: id.into(), x_m: x, y_m: y, kind: NodeKind::Port, tool_id: None }
}

#[test]
fn rails_join_at_their_ends_and_ports_at_the_nearest_point() {
    // a one-way rail along x, a two-way branch from its middle up to y 5
    let rails = [
        Rail { points: vec![[0.0, 0.0], [10.0, 0.0]], two_way: false },
        Rail { points: vec![[5.0, 0.0], [5.0, 5.0]], two_way: true },
    ];
    let ports = [port("P1", 2.0, 1.0), port("P2", 5.0, 5.5)];
    let g = rail_graph("g", &rails, &ports, 1.0, 1);
    // P1 sits 1 m off the rail at x 2 (a new junction), P2 0.5 m past the branch's end
    assert_eq!(shortest_path_m(&g.graph, "P1", "P2"), 1.0 + 3.0 + 5.0 + 0.5);
    assert!(g.graph.nodes.iter().any(|n| n.id == "j-P1" && (n.x_m, n.y_m) == (2.0, 0.0)));
    // the main rail runs one way only: P2 cannot get back to P1
    assert_eq!(shortest_path_m(&g.graph, "P2", "P1"), f64::INFINITY);
    assert_eq!(g.issues, ["port P2 is not connected both ways to P1"]);

    // close the loop: now both ways, the long way round
    let mut looped = rails.to_vec();
    looped.push(Rail { points: vec![[10.0, 0.0], [10.0, -2.0], [0.0, -2.0], [0.0, 0.0]], two_way: false });
    let g = rail_graph("g", &looped, &ports, 1.0, 1);
    assert!(g.issues.is_empty(), "{:?}", g.issues);
    assert_eq!(shortest_path_m(&g.graph, "P2", "P1"), 0.5 + 5.0 + 5.0 + 2.0 + 10.0 + 2.0 + 2.0 + 1.0);
}

#[test]
fn bad_rails_and_ports_are_reported() {
    let rails = [Rail { points: vec![[0.0, 0.0], [0.01, 0.0]], two_way: false }];
    let g = rail_graph("g", &rails, &[port("P", 0.0, 0.0), port("P", 1.0, 1.0)], 1.0, 1);
    assert_eq!(g.issues, ["rail 0 is shorter than 0.05 m", "port P has no rail", "port P is given twice"]);
}

#[test]
fn intrabay_rails_run_down_the_aisle_to_every_tool() {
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
    let place = |id: &str, bay: &str, x: f64, y: f64, rot: f64| {
        let mut v = Placement::default();
        v.tool_id = id.into();
        v.tool_group = bay.into();
        v.bay = bay.into();
        v.x_m = x;
        v.y_m = y;
        v.rotation_deg = rot;
        v
    };
    // bay A: tools 3 m deep (the default footprint, turned) on both sides of an aisle at x 5
    let layout = {
        let mut v = Layout::default();
        v.id = "l".into();
        v.site_id = "s".into();
        v.bays = vec![bay("A", 0.0), bay("B", 100.0)];
        v.placements = vec![place("A-01", "A", 1.5, 3.0, 90.0), place("A-02", "A", 8.5, 12.0, 270.0)];
        v.issues = vec![];
        v
    };
    let groups = [{
        let mut v = ToolGroup::default();
        v.id = "A".into();
        v.equipment_type = "A".into();
        v.count = 2;
        v.dispatch_rule = "fifo".into();
        v.utilization_planned = None;
        v
    }];
    let base = add_stocker(&build_loop(&layout, 1.0, 2), "STK", -5.0).unwrap();
    let g = add_intrabay(&base, &layout, &groups, &BTreeMap::new());
    assert!(g.issues.is_empty(), "{:?}", g.issues);
    let tool = |id: &str| g.graph.nodes.iter().find(|n| n.tool_id.as_deref() == Some(id)).unwrap();
    assert_eq!((tool("A-01").id.as_str(), tool("A-01").x_m, tool("A-01").y_m), ("tool-A-01", 3.0, 3.0));
    assert_eq!((tool("A-02").x_m, tool("A-02").y_m), (7.0, 12.0));
    // up the aisle and across to the tool's face
    assert_eq!(shortest_path_m(&g.graph, "port-A", "tool-A-01"), 3.0 + 2.0);
    assert_eq!(shortest_path_m(&g.graph, "tool-A-02", "port-A"), 2.0 + 12.0);
    // interbay trips stay as they were
    for (a, b) in [("A", "B"), ("B", "STK"), ("STK", "A")] {
        assert_eq!(travel_time_min(&g.graph, a, b, 1.0), travel_time_min(&base, a, b, 1.0), "{a} -> {b}");
    }
}
