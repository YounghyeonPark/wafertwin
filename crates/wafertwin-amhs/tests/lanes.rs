//! Passing lanes where vehicles load.

use wafertwin_amhs::widen_at_ports;
use wafertwin_core::{AmhsEdge, AmhsGraph, AmhsNode, NodeKind};

fn node(id: &str, kind: NodeKind) -> AmhsNode {
    let mut v = AmhsNode::default();
    v.id = id.into();
    v.kind = kind;
    v
}

fn lanes(g: &AmhsGraph, src: &str, dst: &str) -> Option<u32> {
    g.edges.iter().find(|e| e.src == src && e.dst == dst).unwrap().lanes
}

#[test]
fn ports_on_a_loop_and_at_spur_ends_get_lanes_where_vehicles_stop() {
    // a -> p -> b -> j -> a, and a spur j <-> q
    let mut g = AmhsGraph::default();
    g.nodes = vec![
        node("a", NodeKind::Junction),
        node("p", NodeKind::Port),
        node("b", NodeKind::Junction),
        node("j", NodeKind::Junction),
        node("q", NodeKind::Port),
    ];
    g.edges = [("a", "p"), ("p", "b"), ("b", "j"), ("j", "a"), ("j", "q"), ("q", "j")]
        .iter()
        .map(|(s, d)| AmhsEdge::new(*s, *d, 2.0))
        .collect();
    let w = widen_at_ports(&g, 2);
    // on the loop: the edge into the port
    assert_eq!(lanes(&w, "a", "p"), Some(2));
    // a spur's end: the edge into its junction from elsewhere
    assert_eq!(lanes(&w, "b", "j"), Some(2));
    assert_eq!(lanes(&w, "q", "j"), None);
    for (s, d) in [("p", "b"), ("j", "a"), ("j", "q")] {
        assert_eq!(lanes(&w, s, d), None, "{s} -> {d}");
    }
    // the edge field round-trips and is left out when unset
    let json = serde_json::to_string(&w).unwrap();
    assert_eq!(json.matches("\"lanes\"").count(), 2);
}

#[test]
fn a_bay_port_gets_lanes_whatever_its_kind() {
    // SMAT2022: port-{bay} is a junction at the end of a 0 m spur off the
    // bay's entry; vehicles unload there, so the edge into the entry widens
    let mut g = AmhsGraph::default();
    g.nodes = vec![
        node("i", NodeKind::Junction),
        node("e", NodeKind::Junction),
        node("port-B1", NodeKind::Junction),
        node("x", NodeKind::Junction),
    ];
    g.edges = [("i", "e"), ("e", "port-B1"), ("port-B1", "e"), ("e", "x"), ("x", "i")]
        .iter()
        .map(|(s, d)| AmhsEdge::new(*s, *d, 1.5))
        .collect();
    let w = widen_at_ports(&g, 2);
    assert_eq!(lanes(&w, "i", "e"), Some(2));
    assert_eq!(w.edges.iter().filter(|e| e.lanes.is_some()).count(), 1);
}
