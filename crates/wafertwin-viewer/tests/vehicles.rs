//! Vehicle runs in scene.json (vehicle contention, intrabay vehicles).

use std::collections::BTreeMap;

use wafertwin_core::plugins::ExportContext;
use wafertwin_core::{Bay, EventKind, Layout, SimEvent};
use wafertwin_viewer::{scene, scene_json};

fn ev(t: f64, kind: EventKind, lot: &str, at: &str, vehicle: Option<&str>, value: Option<f64>) -> SimEvent {
    let mut e = SimEvent::new(t, kind);
    e.lot_id = Some(lot.into());
    e.location = Some(at.into());
    e.vehicle_id = vehicle.map(Into::into);
    e.value = value;
    e
}

#[test]
fn vehicle_runs_join_up() {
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
    let equipment = BTreeMap::new();
    let ctx = {
        let mut v = ExportContext::default();
        v.equipment = &equipment;
        v
    };
    let v = Some("V001");
    let events = vec![
        // from the line's start to A (drawn at A), then 2 min empty from A to B and loaded back
        ev(0.0, EventKind::MoveStart, "L1", "__start__", v, Some(0.0)),
        ev(1.0, EventKind::MoveEnd, "L1", "A", v, None),
        ev(10.0, EventKind::MoveRequest, "L2", "B", None, None),
        ev(12.0, EventKind::MoveStart, "L2", "B", v, Some(2.0)),
        ev(15.0, EventKind::MoveEnd, "L2", "A", v, None),
    ];
    let s = scene(&layout, &events, &ctx);
    assert_eq!(
        s.vehicles["V001"],
        vec![
            [0.0, 1.0, 5.0, 0.0, 5.0, 0.0, 1.0],
            [10.0, 12.0, 5.0, 0.0, 105.0, 0.0, 0.0],
            [12.0, 15.0, 105.0, 0.0, 5.0, 0.0, 1.0],
        ]
    );
    assert_eq!(s.moves.len(), 1, "lot moves need a bay at both ends");
    // without vehicles the key is left out
    let plain: Vec<SimEvent> = events.iter().filter(|e| e.vehicle_id.is_none()).cloned().collect();
    assert!(!scene_json(&layout, &plain, &ctx).contains("vehicles"));
    assert!(scene_json(&layout, &events, &ctx).contains(r#""vehicles":{"V001":[[0.0,1.0,"#));
}

/// A bay port at (0, 0), a junction 5 m east, tool X's load port 5 m north of
/// it; two-way, 1 m/s (a ride of 10 m takes 1/6 min).
fn intrabay_graph() -> wafertwin_core::AmhsGraph {
    use wafertwin_core::{AmhsEdge, AmhsGraph, AmhsNode, NodeKind};
    let node = |id: &str, x: f64, y: f64, tool: Option<&str>| {
        let mut n = AmhsNode::default();
        n.id = id.into();
        n.x_m = x;
        n.y_m = y;
        n.kind = if tool.is_some() { NodeKind::Port } else { NodeKind::Junction };
        n.tool_id = tool.map(Into::into);
        n
    };
    let mut g = AmhsGraph::default();
    g.id = "g".into();
    g.vehicle_speed_m_s = 1.0;
    g.nodes = vec![node("port-A", 0.0, 0.0, None), node("r1", 5.0, 0.0, None), node("tool-X", 5.0, 5.0, Some("X"))];
    for (a, b) in [("port-A", "r1"), ("r1", "tool-X")] {
        g.edges.push(AmhsEdge::new(a, b, 5.0));
        g.edges.push(AmhsEdge::new(b, a, 5.0));
    }
    g
}

#[test]
fn intrabay_vehicles_run_along_the_rail() {
    let layout = {
        let mut v = Layout::default();
        v.id = "l".into();
        v.site_id = "s".into();
        v.bays = vec![];
        v.placements = vec![];
        v.issues = vec![];
        v
    };
    let (equipment, graph) = (BTreeMap::new(), intrabay_graph());
    let ctx = {
        let mut v = ExportContext::default();
        v.equipment = &equipment;
        v.amhs = Some(&graph);
        v
    };
    let ib = Some("IB-A-01");
    let at_tool = |t: f64, kind: EventKind, lot: &str, vehicle: Option<&str>| {
        let mut e = ev(t, kind, lot, "A", vehicle, Some(0.0));
        e.tool_id = Some("X".into());
        e
    };
    let mut events = vec![
        ev(0.0, EventKind::MoveEnd, "L1", "A", None, None),
        ev(0.0, EventKind::MoveEnd, "L2", "A", None, None),
        // L1 in (the vehicle stands at the bay's port), L2 in (empty back first), L1 out
        at_tool(1.0, EventKind::TrackIn, "L1", None),
        at_tool(1.0, EventKind::IntrabayMove, "L1", ib),
        at_tool(3.0, EventKind::TrackIn, "L2", None),
        at_tool(3.0, EventKind::IntrabayMove, "L2", ib),
        at_tool(20.0, EventKind::TrackOut, "L1", None),
        at_tool(20.0, EventKind::IntrabayMove, "L1", ib),
    ];
    let (inward, outward) = (vec![[0.0, 0.0], [5.0, 0.0], [5.0, 5.0]], vec![[5.0, 5.0], [5.0, 0.0], [0.0, 0.0]]);
    let s = scene(&layout, &events, &ctx);
    assert_eq!(
        s.intrabay_vehicles["IB-A-01"],
        vec![
            (1.0, 1.17, 1.0, inward.clone()),
            (3.0, 3.17, 0.0, outward.clone()),
            (3.17, 3.33, 1.0, inward),
            (20.0, 20.17, 1.0, outward),
        ]
    );
    assert!(s.vehicles.is_empty());
    // blocked on the way: the loaded run ends at the arrival
    let mut arrive = at_tool(20.5, EventKind::IntrabayArrive, "L1", ib);
    arrive.value = Some(0.33);
    events.push(arrive);
    assert_eq!(scene(&layout, &events, &ctx).intrabay_vehicles["IB-A-01"][3].1, 20.5);
    // without intrabay vehicles the key is left out
    assert!(!scene_json(&layout, &events[..3], &ctx).contains("intrabay_vehicles"));
    assert!(
        scene_json(&layout, &events, &ctx).contains(r#""intrabay_vehicles":{"IB-A-01":[[1.0,1.17,1.0,[[0.0,0.0],"#)
    );
}
