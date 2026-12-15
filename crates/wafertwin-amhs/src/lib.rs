//! wafertwin-amhs (M6): build the OHT network and route on it.
//!
//! Built-in network: a one-way interbay loop running past the front of every
//! bay, with one port per bay. [`add_stocker`] puts a stocker on its front
//! leg, [`add_intrabay`] a rail down each bay's aisle with a load port per
//! tool. [`rail_graph`] builds a network from drawn rails and ports (a CAD
//! floor plan). Vehicle dispatching (contention) runs in wafertwin-sim.

use std::cmp::{Ordering, Reverse};
use std::collections::{BTreeMap, BinaryHeap, HashMap, HashSet};

use serde::{Deserialize, Serialize};
use wafertwin_core::validate::Issue;
use wafertwin_core::{AmhsEdge, AmhsGraph, AmhsNode, EquipmentType, Facing, Layout, NodeKind, ToolGroup, Validate};
use wafertwin_numeric::{math, py_round};

/// y of the loop's front leg (metres; bays start at y = 0).
pub const FRONT_Y: f64 = -2.0;
/// y of the loop's return leg.
pub const BACK_Y: f64 = -4.0;
/// Load and unload time added to every move, in minutes.
pub const HANDLING_MIN: f64 = 1.0;

fn node(id: String, x_m: f64, y_m: f64, kind: NodeKind) -> AmhsNode {
    {
        let mut v = AmhsNode::default();
        v.id = id;
        v.x_m = x_m;
        v.y_m = y_m;
        v.kind = kind;
        v.tool_id = None;
        v
    }
}

fn edge(src: &AmhsNode, dst: &AmhsNode, length_m: f64) -> AmhsEdge {
    AmhsEdge::new(src.id.clone(), dst.id.clone(), length_m)
}

/// Distance rounded to millimetres, as the Python reference does.
fn dist(a: &AmhsNode, b: &AmhsNode) -> f64 {
    // CPython's math.hypot is not libm's hypot; on this axis-aligned loop
    // one of the two terms is always 0 and both return |other| exactly.
    py_round(math::hypot(a.x_m - b.x_m, a.y_m - b.y_m), 3)
}

/// Distance of the turns of a loop through several rows from the bays (m).
pub const ROW_TURN_M: f64 = 6.0;

/// One-way loop along the bay fronts with a spur to each bay's port.
///
/// Bays in one row (all at the same y): the loop runs east along their
/// fronts ([`FRONT_Y`] below them) and back west further out ([`BACK_Y`]).
/// Bays in several rows (each facing lower y): a serpentine, east along the
/// first row's fronts, west along the second's, ..., turning [`ROW_TURN_M`]
/// beside the outermost bays (corner junctions `k-w{row}`, `k-e{row}`), and
/// back to the first row along the west side (even rows) or along
/// [`BACK_Y`] (odd rows).
/// Bays facing north (spines): see [`build_spines`].
pub fn build_loop(layout: &Layout, speed_m_s: f64, vehicles: u32) -> AmhsGraph {
    if layout.bays.iter().any(|b| b.faces == Facing::North) {
        return build_spines(layout, speed_m_s, vehicles);
    }
    let mut ys: Vec<f64> = layout.bays.iter().map(|b| b.y_m).collect();
    ys.sort_by(f64::total_cmp);
    ys.dedup();
    if ys.len() > 1 {
        return build_rows(layout, &ys, speed_m_s, vehicles);
    }
    let id = format!("amhs-{}", layout.id);
    let mut bays: Vec<_> = layout.bays.iter().collect();
    bays.sort_by(|a, b| a.x_m.total_cmp(&b.x_m)); // stable, like Python's sorted()
    if bays.is_empty() {
        // The Python reference returns the schema defaults here, not the arguments.
        return {
            let mut v = AmhsGraph::default();
            v.id = id;
            v.nodes = vec![];
            v.edges = vec![];
            v.vehicle_speed_m_s = 3.0;
            v.vehicles = 10;
            v
        };
    }

    let (mut nodes, mut edges, mut front) = (Vec::new(), Vec::new(), Vec::new());
    for b in &bays {
        let cx = b.x_m + b.width_m / 2.0;
        let j = node(format!("j-{}", b.id), cx, FRONT_Y, NodeKind::Junction);
        let p = node(format!("port-{}", b.id), cx, 0.0, NodeKind::Port);
        let d = FRONT_Y.abs();
        edges.push(edge(&j, &p, d));
        edges.push(edge(&p, &j, d));
        front.push(j.clone());
        nodes.push(j);
        nodes.push(p);
    }
    for w in front.windows(2) {
        edges.push(edge(&w[0], &w[1], dist(&w[0], &w[1])));
    }
    let (first, last) = (&front[0], &front[front.len() - 1]);
    let left = node("j-return-left".into(), first.x_m, BACK_Y, NodeKind::Junction);
    let right = node("j-return-right".into(), last.x_m, BACK_Y, NodeKind::Junction);
    edges.push(edge(last, &right, dist(last, &right)));
    edges.push(edge(&right, &left, dist(&right, &left)));
    edges.push(edge(&left, first, dist(&left, first)));
    nodes.push(left);
    nodes.push(right);
    {
        let mut v = AmhsGraph::default();
        v.id = id;
        v.nodes = nodes;
        v.edges = edges;
        v.vehicle_speed_m_s = speed_m_s;
        v.vehicles = vehicles;
        v
    }
}

fn build_rows(layout: &Layout, ys: &[f64], speed_m_s: f64, vehicles: u32) -> AmhsGraph {
    let x_w = layout.bays.iter().map(|b| b.x_m).fold(f64::INFINITY, f64::min) - ROW_TURN_M;
    let x_e = layout.bays.iter().map(|b| b.x_m + b.width_m).fold(f64::NEG_INFINITY, f64::max) + ROW_TURN_M;
    let (mut nodes, mut edges) = (Vec::new(), Vec::new());
    // the loop's nodes in driving order
    let mut lane: Vec<AmhsNode> = Vec::new();
    for (r, &y) in ys.iter().enumerate() {
        let lane_y = y + FRONT_Y;
        let mut bays: Vec<_> = layout.bays.iter().filter(|b| b.y_m == y).collect();
        bays.sort_by(|a, b| a.x_m.total_cmp(&b.x_m));
        let east = r % 2 == 0;
        if !east {
            bays.reverse();
        }
        let w = node(format!("k-w{r}"), x_w, lane_y, NodeKind::Junction);
        let e = node(format!("k-e{r}"), x_e, lane_y, NodeKind::Junction);
        lane.push(if east { w.clone() } else { e.clone() });
        for b in bays {
            let cx = b.x_m + b.width_m / 2.0;
            let j = node(format!("j-{}", b.id), cx, lane_y, NodeKind::Junction);
            let p = node(format!("port-{}", b.id), cx, y, NodeKind::Port);
            let d = FRONT_Y.abs();
            edges.push(edge(&j, &p, d));
            edges.push(edge(&p, &j, d));
            nodes.push(p);
            lane.push(j);
        }
        lane.push(if east { e } else { w });
    }
    if ys.len() % 2 == 1 {
        // the last row runs east: back along the return leg
        let right = node("j-return-right".into(), x_e, BACK_Y, NodeKind::Junction);
        let left = node("j-return-left".into(), x_w, BACK_Y, NodeKind::Junction);
        lane.push(right);
        lane.push(left);
    }
    for k in 0..lane.len() {
        let (a, b) = (&lane[k], &lane[(k + 1) % lane.len()]);
        edges.push(edge(a, b, dist(a, b)));
    }
    nodes.extend(lane);
    {
        let mut v = AmhsGraph::default();
        v.id = format!("amhs-{}", layout.id);
        v.nodes = nodes;
        v.edges = edges;
        v.vehicle_speed_m_s = speed_m_s;
        v.vehicles = vehicles;
        v
    }
}

/// A spine's racetrack: its south leg runs east at `south_y`, its north leg
/// west at `north_y`; bays beside each leg.
struct Spine<'a> {
    south_y: f64,
    north_y: f64,
    south: Vec<&'a wafertwin_core::Bay>,
    north: Vec<&'a wafertwin_core::Bay>,
}

/// The network of a layout with bays facing north: bay rows grouped into
/// spines, a north-facing row with the south-facing row whose front lies
/// more than `2 |FRONT_Y|` above it (their aisle), else a row alone. Each
/// spine gets a racetrack: east along its south leg (`|FRONT_Y|` above the
/// north-facing fronts), west along its north leg (`|FRONT_Y|` below the
/// south-facing fronts), turning at [`ROW_TURN_M`] beside the outermost bays
/// (corners `k{s}-sw`, `k{s}-se`, `k{s}-ne`, `k{s}-nw`); a lone row's other
/// leg runs 2 m further out. Two-way crossovers join the legs at every bay
/// column (junctions `x{s}-{c}-s`/`-n` where a leg has no bay), so a move
/// rarely goes round the racetrack. Spines are joined by trunks: north
/// along the west side (`k{s}-nw` to `k{s+1}-sw`) and south along the east
/// side (`k{s+1}-se` to `k{s}-ne`).
pub fn build_spines(layout: &Layout, speed_m_s: f64, vehicles: u32) -> AmhsGraph {
    let id = format!("amhs-{}", layout.id);
    let d = FRONT_Y.abs();
    // the bay rows: (front y, facing), bottom to top
    let mut sides: Vec<(f64, Facing)> = layout.bays.iter().map(|b| (b.front_y(), b.faces)).collect();
    sides.sort_by(|a, b| a.0.total_cmp(&b.0).then((a.1 == Facing::South).cmp(&(b.1 == Facing::South))));
    sides.dedup();
    let row = |side: (f64, Facing)| {
        let mut bays: Vec<_> = layout.bays.iter().filter(|b| b.faces == side.1 && b.front_y() == side.0).collect();
        bays.sort_by(|a, b| a.x_m.total_cmp(&b.x_m));
        bays
    };
    let mut spines = Vec::new();
    let mut k = 0;
    while k < sides.len() {
        let (y, faces) = sides[k];
        if faces == Facing::North {
            if let Some(&(y2, Facing::South)) = sides.get(k + 1).filter(|s| s.0 - y > 2.0 * d) {
                spines.push(Spine { south_y: y + d, north_y: y2 - d, south: row(sides[k]), north: row(sides[k + 1]) });
                k += 2;
                continue;
            }
            spines.push(Spine { south_y: y + d, north_y: y + 2.0 * d, south: row(sides[k]), north: vec![] });
        } else {
            spines.push(Spine { south_y: y - 2.0 * d, north_y: y - d, south: vec![], north: row(sides[k]) });
        }
        k += 1;
    }
    let x_w = layout.bays.iter().map(|b| b.x_m).fold(f64::INFINITY, f64::min) - ROW_TURN_M;
    let x_e = layout.bays.iter().map(|b| b.x_m + b.width_m).fold(f64::NEG_INFINITY, f64::max) + ROW_TURN_M;
    let (mut nodes, mut edges) = (Vec::new(), Vec::new());
    let centre = |b: &wafertwin_core::Bay| b.x_m + b.width_m / 2.0;
    for (s, sp) in spines.iter().enumerate() {
        // bay columns of the spine, west to east
        let mut cols: Vec<f64> = sp.south.iter().chain(&sp.north).map(|b| centre(b)).collect();
        cols.sort_by(f64::total_cmp);
        cols.dedup();
        let mut legs = Vec::new();
        for (leg, bays, y, tag) in [("s", &sp.south, sp.south_y, "s"), ("n", &sp.north, sp.north_y, "n")] {
            let mut lane = vec![node(format!("k{s}-{leg}w"), x_w, y, NodeKind::Junction)];
            for (c, &x) in cols.iter().enumerate() {
                let j = match bays.iter().find(|b| centre(b) == x) {
                    Some(b) => {
                        let j = node(format!("j-{}", b.id), x, y, NodeKind::Junction);
                        let p = node(format!("port-{}", b.id), x, b.front_y(), NodeKind::Port);
                        edges.push(edge(&j, &p, dist(&j, &p)));
                        edges.push(edge(&p, &j, dist(&p, &j)));
                        nodes.push(p);
                        j
                    }
                    None => node(format!("x{s}-{c}-{tag}"), x, y, NodeKind::Junction),
                };
                lane.push(j);
            }
            lane.push(node(format!("k{s}-{leg}e"), x_e, y, NodeKind::Junction));
            legs.push(lane);
        }
        let (south, mut north) = (legs.remove(0), legs.remove(0));
        // crossovers both ways at every column
        for c in 1..south.len() - 1 {
            edges.push(edge(&south[c], &north[c], dist(&south[c], &north[c])));
            edges.push(edge(&north[c], &south[c], dist(&north[c], &south[c])));
        }
        north.reverse(); // driving order: east to west
        for lane in [&south, &north] {
            for w in lane.windows(2) {
                edges.push(edge(&w[0], &w[1], dist(&w[0], &w[1])));
            }
        }
        let (se, ne, nw, sw) = (&south[south.len() - 1], &north[0], &north[north.len() - 1], &south[0]);
        edges.push(edge(se, ne, dist(se, ne)));
        edges.push(edge(nw, sw, dist(nw, sw)));
        nodes.extend(south);
        nodes.extend(north);
    }
    let at = |nodes: &[AmhsNode], id: String| nodes.iter().find(|n| n.id == id).cloned().expect("corner");
    for s in 1..spines.len() {
        let (nw, sw) = (at(&nodes, format!("k{}-nw", s - 1)), at(&nodes, format!("k{s}-sw")));
        let (se, ne) = (at(&nodes, format!("k{s}-se")), at(&nodes, format!("k{}-ne", s - 1)));
        edges.push(edge(&nw, &sw, dist(&nw, &sw)));
        edges.push(edge(&se, &ne, dist(&se, &ne)));
    }
    {
        let mut v = AmhsGraph::default();
        v.id = id;
        v.nodes = nodes;
        v.edges = edges;
        v.vehicle_speed_m_s = speed_m_s;
        v.vehicles = vehicles;
        v
    }
}

/// Why a stocker cannot be added.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum StockerError {
    /// The graph is not a loop from [`build_loop`].
    #[error("not a loop from build_loop: no {0} node")]
    NotALoop(&'static str),
    /// A node `port-{name}` exists already.
    #[error("the graph has a port {0:?} already")]
    Exists(String),
}

/// The loop with a stocker `name` at `x_m` on its front leg: a stocker port
/// `port-{name}` (kind `stocker`, at y = 0) on a spur from a new junction
/// `j-{name}`. Before the first bay or past the last the loop is lengthened
/// to reach it. Routing treats the stocker like a bay named `name`.
/// On a network from [`build_spines`] the stocker goes on the first spine's
/// south leg (between its corners), its port [`FRONT_Y`] below the leg.
pub fn add_stocker(graph: &AmhsGraph, name: &str, x_m: f64) -> Result<AmhsGraph, StockerError> {
    let port_id = format!("port-{name}");
    if graph.nodes.iter().any(|n| n.id == port_id) {
        return Err(StockerError::Exists(port_id));
    }
    if graph.nodes.iter().any(|n| n.id == "k0-sw") {
        return stocker_on_spine(graph, name, x_m);
    }
    let mut g = graph.clone();
    let pos = |g: &AmhsGraph, id: &str| g.nodes.iter().position(|n| n.id == id);
    let left = pos(&g, "j-return-left");
    let right = pos(&g, "j-return-right");
    let mut front: Vec<AmhsNode> = g
        .nodes
        .iter()
        .filter(|n| {
            n.kind == NodeKind::Junction && n.y_m == FRONT_Y && n.id.starts_with("j-") && !n.id.starts_with("j-return")
        })
        .cloned()
        .collect();
    front.sort_by(|a, b| a.x_m.total_cmp(&b.x_m));
    let (Some(first), Some(last)) = (front.first().cloned(), front.last().cloned()) else {
        return Err(StockerError::NotALoop("front junction"));
    };
    let j = node(format!("j-{name}"), x_m, FRONT_Y, NodeKind::Junction);
    let p = node(port_id, x_m, 0.0, NodeKind::Stocker);
    let without = |g: &mut AmhsGraph, src: &str, dst: &str| g.edges.retain(|e| !(e.src == src && e.dst == dst));
    // the loop node before `id` and after it (not its port)
    let before = |g: &AmhsGraph, id: &str| {
        g.edges.iter().find(|e| e.dst == id && !e.src.starts_with("port-")).and_then(|e| pos(g, &e.src))
    };
    let after = |g: &AmhsGraph, id: &str| {
        g.edges.iter().find(|e| e.src == id && !e.dst.starts_with("port-")).and_then(|e| pos(g, &e.dst))
    };
    // a loop through several rows: put the stocker on the edge to the first bay or from the last
    let split = |g: &mut AmhsGraph, a: &AmhsNode, b: &AmhsNode, j: &AmhsNode| {
        without(g, &a.id, &b.id);
        g.edges.push(edge(a, j, dist(a, j)));
        g.edges.push(edge(j, b, dist(j, b)));
    };
    let into_first = before(&g, &first.id).map(|k| g.nodes[k].clone());
    let out_of_last = after(&g, &last.id).map(|k| g.nodes[k].clone());
    if x_m < first.x_m && into_first.as_ref().is_some_and(|a| a.id != "j-return-left") {
        let a = into_first.expect("checked");
        if x_m <= a.x_m {
            return Err(StockerError::NotALoop("rail before the first bay that far out"));
        }
        split(&mut g, &a, &first, &j);
    } else if x_m > last.x_m && out_of_last.as_ref().is_some_and(|b| b.id != "j-return-right") {
        let b = out_of_last.expect("checked");
        if x_m >= b.x_m {
            return Err(StockerError::NotALoop("rail past the last bay that far out"));
        }
        split(&mut g, &last, &b, &j);
    } else if x_m < first.x_m {
        let left = left.ok_or(StockerError::NotALoop("j-return-left"))?;
        // move the return leg's left end out to the stocker
        without(&mut g, "j-return-left", &first.id);
        g.nodes[left].x_m = x_m;
        let l = g.nodes[left].clone();
        g.edges.push(edge(&l, &j, dist(&l, &j)));
        g.edges.push(edge(&j, &first, dist(&j, &first)));
    } else if x_m > last.x_m {
        let right = right.ok_or(StockerError::NotALoop("j-return-right"))?;
        without(&mut g, &last.id, "j-return-right");
        g.nodes[right].x_m = x_m;
        let r = g.nodes[right].clone();
        g.edges.push(edge(&last, &j, dist(&last, &j)));
        g.edges.push(edge(&j, &r, dist(&j, &r)));
    } else {
        let k = front.windows(2).position(|w| w[0].x_m <= x_m && x_m <= w[1].x_m).unwrap_or(0);
        let (a, b) = (&front[k], &front[k + 1]);
        without(&mut g, &a.id, &b.id);
        g.edges.push(edge(a, &j, dist(a, &j)));
        g.edges.push(edge(&j, b, dist(&j, b)));
    }
    if let (Some(left), Some(right)) = (left, right) {
        let (l, r) = (g.nodes[left].clone(), g.nodes[right].clone());
        for e in g.edges.iter_mut().filter(|e| e.src == r.id && e.dst == l.id) {
            e.length_m = dist(&r, &l);
        }
    }
    g.edges.push(edge(&j, &p, FRONT_Y.abs()));
    g.edges.push(edge(&p, &j, FRONT_Y.abs()));
    g.nodes.push(j);
    g.nodes.push(p);
    Ok(g)
}

/// The network with a buffer stocker `{prefix}-{k}` in the middle of each
/// lane that bays hang off (`k` from the lowest lane): its junction splits the
/// lane edge across the gap between the lane's two middle bay junctions (the
/// first junction's east side for a lane with one bay), its port (kind
/// `stocker`) stands level with the lane's bay ports. Works on every network
/// from [`build_loop`], with or without [`add_stocker`]; add intrabay rails
/// afterwards.
pub fn add_lane_stockers(graph: &AmhsGraph, prefix: &str) -> Result<AmhsGraph, StockerError> {
    let at = |id: &str| graph.nodes.iter().find(|n| n.id == id);
    // bay junctions (an edge to a bay port) and their port's y, per lane y
    let mut lanes: BTreeMap<i64, (f64, f64, Vec<f64>)> = BTreeMap::new();
    for e in &graph.edges {
        let (Some(j), Some(p)) = (at(&e.src), at(&e.dst)) else { continue };
        if j.kind == NodeKind::Junction && p.kind == NodeKind::Port && p.tool_id.is_none() {
            let lane = lanes.entry((j.y_m * 1000.0).round() as i64).or_insert((j.y_m, p.y_m, Vec::new()));
            lane.2.push(j.x_m);
        }
    }
    let mut g = graph.clone();
    for (k, (y, port_y, mut xs)) in lanes.into_values().enumerate() {
        xs.sort_by(f64::total_cmp);
        xs.dedup();
        let m = xs.len() / 2;
        let x = if xs.len() >= 2 { (xs[m - 1] + xs[m]) / 2.0 } else { xs[0] + 1.0 };
        let x = py_round(x, 3);
        let name = format!("{prefix}-{k}");
        let port_id = format!("port-{name}");
        if g.nodes.iter().any(|n| n.id == port_id) {
            return Err(StockerError::Exists(port_id));
        }
        let node_at = |g: &AmhsGraph, id: &str| g.nodes.iter().find(|n| n.id == id).cloned();
        let split = g.edges.iter().position(|e| {
            let (Some(a), Some(b)) = (node_at(&g, &e.src), node_at(&g, &e.dst)) else { return false };
            a.kind == NodeKind::Junction
                && b.kind == NodeKind::Junction
                && a.y_m == y
                && b.y_m == y
                && a.x_m.min(b.x_m) < x
                && x < a.x_m.max(b.x_m)
        });
        let Some(split) = split else { return Err(StockerError::NotALoop("lane edge at the stocker")) };
        let e = g.edges.remove(split);
        let (a, b) = (node_at(&g, &e.src).expect("checked"), node_at(&g, &e.dst).expect("checked"));
        let j = node(format!("j-{name}"), x, y, NodeKind::Junction);
        let p = node(port_id, x, port_y, NodeKind::Stocker);
        g.edges.push(edge(&a, &j, dist(&a, &j)));
        g.edges.push(edge(&j, &b, dist(&j, &b)));
        g.edges.push(edge(&j, &p, dist(&j, &p)));
        g.edges.push(edge(&p, &j, dist(&p, &j)));
        g.nodes.push(j);
        g.nodes.push(p);
    }
    Ok(g)
}

fn stocker_on_spine(graph: &AmhsGraph, name: &str, x_m: f64) -> Result<AmhsGraph, StockerError> {
    let mut g = graph.clone();
    let at = |id: &str| g.nodes.iter().find(|n| n.id == id);
    let y = at("k0-sw").expect("checked").y_m;
    // the south leg's edges run east between two nodes at its y
    let on_leg = |id: &str| at(id).is_some_and(|n| n.y_m == y && n.kind == NodeKind::Junction);
    let k = g
        .edges
        .iter()
        .position(|e| {
            on_leg(&e.src) && on_leg(&e.dst) && {
                let (a, b) = (at(&e.src).expect("on leg"), at(&e.dst).expect("on leg"));
                a.x_m < x_m && x_m < b.x_m
            }
        })
        .ok_or(StockerError::NotALoop("south leg of spine 0 at that x"))?;
    let e = g.edges.remove(k);
    let (a, b) = (at(&e.src).expect("on leg").clone(), at(&e.dst).expect("on leg").clone());
    let j = node(format!("j-{name}"), x_m, y, NodeKind::Junction);
    let p = node(format!("port-{name}"), x_m, y + FRONT_Y, NodeKind::Stocker);
    g.edges.push(edge(&a, &j, dist(&a, &j)));
    g.edges.push(edge(&j, &b, dist(&j, &b)));
    g.edges.push(edge(&j, &p, FRONT_Y.abs()));
    g.edges.push(edge(&p, &j, FRONT_Y.abs()));
    g.nodes.push(j);
    g.nodes.push(p);
    Ok(g)
}

/// A drawn rail: vehicles run from each point to the next (both ways if
/// `two_way`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rail {
    /// Points (x, y) in metres, in the direction of travel.
    pub points: Vec<[f64; 2]>,
    /// Vehicles run both ways.
    #[serde(default)]
    pub two_way: bool,
}

impl Validate for Rail {
    fn check(&self, path: &str, issues: &mut Vec<Issue>) {
        if self.points.len() < 2 {
            issues.push(Issue { path: format!("{path}.points"), message: "needs at least 2 points".into() });
        }
        if self.points.iter().flatten().any(|v| !v.is_finite()) {
            issues.push(Issue { path: format!("{path}.points"), message: "must be finite".into() });
        }
    }
}

fn d_port() -> NodeKind {
    NodeKind::Port
}

/// A port to connect to the nearest rail: a bay's (`port-{bay}`), a tool's
/// load port (`tool_id` set) or a stocker.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RailPort {
    /// Node id.
    pub id: String,
    /// x in metres.
    pub x_m: f64,
    /// y in metres.
    pub y_m: f64,
    /// `port` or `stocker`.
    #[serde(default = "d_port")]
    pub kind: NodeKind,
    /// The tool, for a load port.
    #[serde(default)]
    pub tool_id: Option<String>,
}

impl Validate for RailPort {
    fn check(&self, path: &str, issues: &mut Vec<Issue>) {
        if !(self.x_m.is_finite() && self.y_m.is_finite()) {
            issues.push(Issue { path: format!("{path}.x_m"), message: "must be finite".into() });
        }
    }
}

/// A network and what is wrong with it.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[non_exhaustive]
pub struct RailGraph {
    /// The network.
    pub graph: AmhsGraph,
    /// Ports without a rail or cut off from the others, rails too short.
    pub issues: Vec<String>,
}

/// Points closer than this (metres) are one.
pub const SNAP_M: f64 = 0.05;

/// Distance from `p` to the segment `a`-`b`, and where along it (0..1) the
/// nearest point lies.
fn to_segment(p: (f64, f64), a: (f64, f64), b: (f64, f64)) -> (f64, f64) {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len2 = dx * dx + dy * dy;
    let t = if len2 > 0.0 { (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / len2).clamp(0.0, 1.0) } else { 0.0 };
    let (qx, qy) = (a.0 + t * dx, a.1 + t * dy);
    (math::hypot(p.0 - qx, p.1 - qy), t)
}

/// A network from drawn rails and ports. Rail points within [`SNAP_M`] of
/// each other become one node (`r{n}`), a rail end on another rail splits
/// it (a junction), and each port is joined to the nearest point of the
/// nearest rail by a two-way spur (a junction `j-{port}` where that point is
/// no node yet).
pub fn rail_graph(id: &str, rails: &[Rail], ports: &[RailPort], speed_m_s: f64, vehicles: u32) -> RailGraph {
    let mut issues = Vec::new();
    let mut nodes: Vec<AmhsNode> = Vec::new();
    let mut segs: Vec<(usize, usize, bool)> = Vec::new();
    let xy = |n: &AmhsNode| (n.x_m, n.y_m);
    let vertex = |nodes: &mut Vec<AmhsNode>, x: f64, y: f64| -> usize {
        if let Some(i) = nodes.iter().position(|n| math::hypot(n.x_m - x, n.y_m - y) <= SNAP_M) {
            return i;
        }
        nodes.push(node(format!("r{}", nodes.len()), x, y, NodeKind::Junction));
        nodes.len() - 1
    };
    for (k, rail) in rails.iter().enumerate() {
        let idx: Vec<usize> = rail.points.iter().map(|p| vertex(&mut nodes, p[0], p[1])).collect();
        let before = segs.len();
        for w in idx.windows(2) {
            if w[0] != w[1] {
                segs.push((w[0], w[1], rail.two_way));
            }
        }
        if segs.len() == before {
            issues.push(format!("rail {k} is shorter than {SNAP_M} m"));
        }
    }
    // a node on another segment's inside splits it
    let mut changed = true;
    while changed {
        changed = false;
        for n in 0..nodes.len() {
            for s in 0..segs.len() {
                let (a, b, two_way) = segs[s];
                if n == a || n == b {
                    continue;
                }
                let (d, t) = to_segment(xy(&nodes[n]), xy(&nodes[a]), xy(&nodes[b]));
                if d <= SNAP_M && t > 0.0 && t < 1.0 {
                    segs[s] = (a, n, two_way);
                    segs.push((n, b, two_way));
                    changed = true;
                }
            }
        }
    }
    let mut spurs: Vec<(usize, usize)> = Vec::new();
    let mut seen = HashSet::new();
    for p in ports {
        if !seen.insert(p.id.as_str()) || nodes.iter().any(|n| n.id == p.id) {
            issues.push(format!("port {} is given twice", p.id));
            continue;
        }
        let at = (p.x_m, p.y_m);
        let nearest = (0..segs.len())
            .map(|s| (to_segment(at, xy(&nodes[segs[s].0]), xy(&nodes[segs[s].1])), s))
            .min_by(|x, y| x.0.0.total_cmp(&y.0.0));
        let mut port = node(p.id.clone(), p.x_m, p.y_m, p.kind);
        port.tool_id = p.tool_id.clone();
        nodes.push(port);
        let pi = nodes.len() - 1;
        let Some(((_, t), s)) = nearest else {
            issues.push(format!("port {} has no rail", p.id));
            continue;
        };
        let (a, b, two_way) = segs[s];
        let (ax, ay) = xy(&nodes[a]);
        let q = (ax + t * (nodes[b].x_m - ax), ay + t * (nodes[b].y_m - ay));
        let j = if math::hypot(q.0 - ax, q.1 - ay) <= SNAP_M {
            a
        } else if math::hypot(q.0 - nodes[b].x_m, q.1 - nodes[b].y_m) <= SNAP_M {
            b
        } else {
            nodes.push(node(format!("j-{}", p.id), py_round(q.0, 3), py_round(q.1, 3), NodeKind::Junction));
            let j = nodes.len() - 1;
            segs[s] = (a, j, two_way);
            segs.push((j, b, two_way));
            j
        };
        spurs.push((j, pi));
    }
    let mut edges = Vec::new();
    for &(a, b, two_way) in &segs {
        edges.push(edge(&nodes[a], &nodes[b], dist(&nodes[a], &nodes[b])));
        if two_way {
            edges.push(edge(&nodes[b], &nodes[a], dist(&nodes[a], &nodes[b])));
        }
    }
    for &(j, p) in &spurs {
        edges.push(edge(&nodes[j], &nodes[p], dist(&nodes[j], &nodes[p])));
        edges.push(edge(&nodes[p], &nodes[j], dist(&nodes[j], &nodes[p])));
    }
    let graph = {
        let mut v = AmhsGraph::default();
        v.id = id.to_owned();
        v.nodes = nodes;
        v.edges = edges;
        v.vehicle_speed_m_s = speed_m_s;
        v.vehicles = vehicles;
        v
    };
    // every port reaches the first and back
    if let Some(first) = ports.first().filter(|p| graph.nodes.iter().any(|n| n.id == p.id)) {
        let fwd = reach(&graph, &first.id, false);
        let back = reach(&graph, &first.id, true);
        for p in &ports[1..] {
            if !(fwd.contains(p.id.as_str()) && back.contains(p.id.as_str())) {
                issues.push(format!("port {} is not connected both ways to {}", p.id, first.id));
            }
        }
    }
    RailGraph { graph, issues }
}

/// Nodes reachable from `src` (along the edges, or against them).
fn reach<'a>(graph: &'a AmhsGraph, src: &'a str, reverse: bool) -> HashSet<&'a str> {
    let mut adj: HashMap<&str, Vec<&str>> = HashMap::new();
    for e in &graph.edges {
        let (a, b) = if reverse { (&e.dst, &e.src) } else { (&e.src, &e.dst) };
        adj.entry(a).or_default().push(b);
    }
    let mut seen = HashSet::from([src]);
    let mut stack = vec![src];
    while let Some(n) = stack.pop() {
        for &m in adj.get(n).map(Vec::as_slice).unwrap_or_default() {
            if seen.insert(m) {
                stack.push(m);
            }
        }
    }
    seen
}

/// Footprint (width, depth) of a tool without equipment data, in metres.
const DEFAULT_FOOTPRINT_M: (f64, f64) = (2.0, 3.0);

/// The network with an intrabay rail in each bay: a two-way rail up the
/// middle of the bay's free aisle, from its port to the last tool, and a
/// load port `tool-{id}` on each tool's face towards the aisle. Existing
/// junctions are renamed (`r{n}`); ports and stockers keep their ids, so add
/// stockers first.
pub fn add_intrabay(
    graph: &AmhsGraph,
    layout: &Layout,
    tool_groups: &[ToolGroup],
    equipment: &BTreeMap<String, EquipmentType>,
) -> RailGraph {
    let is_port = |n: &AmhsNode| n.kind != NodeKind::Junction;
    let mut rails: Vec<Rail> = graph
        .edges
        .iter()
        .map(|e| Rail { points: vec![pos(graph, &e.src), pos(graph, &e.dst)], two_way: false })
        .collect();
    let mut ports: Vec<RailPort> = graph
        .nodes
        .iter()
        .filter(|n| is_port(n))
        .map(|n| RailPort { id: n.id.clone(), x_m: n.x_m, y_m: n.y_m, kind: n.kind, tool_id: n.tool_id.clone() })
        .collect();
    let type_of: HashMap<&str, &str> = tool_groups.iter().map(|g| (g.id.as_str(), g.equipment_type.as_str())).collect();
    for bay in &layout.bays {
        let Some(port) = graph.nodes.iter().find(|n| n.id == format!("port-{}", bay.id)) else { continue };
        let tools: Vec<_> = layout.placements.iter().filter(|p| p.bay == bay.id).collect();
        if tools.is_empty() {
            continue;
        }
        let cx = bay.x_m + bay.width_m / 2.0;
        // each tool's extent across the bay; the aisle is the widest free gap
        let mut spans: Vec<(f64, f64, f64, &str)> = tools
            .iter()
            .map(|p| {
                let t = type_of.get(p.tool_group.as_str()).copied().unwrap_or(&p.tool_group);
                let (w, d) = equipment.get(t).map_or(DEFAULT_FOOTPRINT_M, |e| e.footprint_m);
                let ex = if (p.rotation_deg.rem_euclid(180.0) - 90.0).abs() < 1e-9 { d } else { w };
                (p.x_m - ex / 2.0, p.x_m + ex / 2.0, p.y_m, p.tool_id.as_str())
            })
            .collect();
        spans.sort_by(|a, b| a.0.total_cmp(&b.0));
        let (mut best, mut edge_x) = ((0.0, cx), bay.x_m);
        for s in spans.iter().map(|s| (s.0, s.1)).chain([(bay.x_m + bay.width_m, f64::INFINITY)]) {
            if s.0 - edge_x > best.0 {
                best = (s.0 - edge_x, (s.0 + edge_x) / 2.0);
            }
            edge_x = edge_x.max(s.1);
        }
        let ax = py_round(best.1, 3);
        // from the front to the farthest tool
        let far = match bay.faces {
            Facing::South => spans.iter().map(|s| s.2).fold(bay.y_m, f64::max),
            Facing::North => spans.iter().map(|s| s.2).fold(bay.front_y(), f64::min),
        };
        rails.push(Rail { points: vec![[port.x_m, port.y_m], [ax, bay.front_y()], [ax, far]], two_way: true });
        for (x0, x1, y, id) in spans {
            let face = if (x0 + x1) / 2.0 < ax { x1 } else { x0 };
            ports.push(RailPort {
                id: format!("tool-{id}"),
                x_m: py_round(face, 3),
                y_m: y,
                kind: NodeKind::Port,
                tool_id: Some(id.to_owned()),
            });
        }
    }
    let mut built = rail_graph(&graph.id, &rails, &ports, graph.vehicle_speed_m_s, graph.vehicles);
    built.graph.vehicle_accel_m_s2 = graph.vehicle_accel_m_s2;
    built.graph.vehicle_decel_m_s2 = graph.vehicle_decel_m_s2;
    built
}

fn pos(graph: &AmhsGraph, id: &str) -> [f64; 2] {
    graph.nodes.iter().find(|n| n.id == id).map_or([0.0, 0.0], |n| [n.x_m, n.y_m])
}

/// Heap entry ordered like Python's `(distance, node)` tuples.
struct Item<'a>(f64, &'a str);

impl PartialEq for Item<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}
impl Eq for Item<'_> {}
impl PartialOrd for Item<'_> {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Item<'_> {
    fn cmp(&self, other: &Self) -> Ordering {
        self.0.total_cmp(&other.0).then_with(|| self.1.cmp(other.1))
    }
}

/// The graph with `lanes` one-way lanes on the edges where vehicles stop
/// to load under rail blocking with ports on the line, at every port: a
/// tool's load port, a stocker, or a bay's `port-{bay}` (whatever its kind:
/// SMAT2022 bay ports are junctions). Those are the edges into the port,
/// or, when it ends a spur (every edge out of it goes back where the edges
/// in come from), the edges into the spur's junction from elsewhere. Other
/// edges keep theirs.
pub fn widen_at_ports(graph: &AmhsGraph, lanes: u32) -> AmhsGraph {
    let mut out = graph.clone();
    let ports = graph.nodes.iter().filter(|n| n.kind != NodeKind::Junction || n.id.starts_with("port-"));
    let mut wide: HashSet<(&str, &str)> = HashSet::new();
    for p in ports {
        let id = p.id.as_str();
        let mut next = graph.edges.iter().filter(|e| e.src == id).map(|e| e.dst.as_str());
        let spur =
            next.next().filter(|&f| next.all(|d| d == f) && graph.edges.iter().all(|e| e.dst != id || e.src == f));
        match spur {
            Some(junction) => wide.extend(
                graph.edges.iter().filter(|e| e.dst == junction && e.src != id).map(|e| (e.src.as_str(), junction)),
            ),
            None => wide.extend(graph.edges.iter().filter(|e| e.dst == id).map(|e| (e.src.as_str(), id))),
        }
    }
    for e in &mut out.edges {
        if wide.contains(&(e.src.as_str(), e.dst.as_str())) {
            e.lanes = Some(lanes);
        }
    }
    out
}

/// Dijkstra on the directed rail graph; infinity if unreachable.
///
/// Same algorithm and tie-breaking as the Python reference, so the distance is
/// summed along the same path and equal to the last bit.
pub fn shortest_path_m(graph: &AmhsGraph, src: &str, dst: &str) -> f64 {
    path_m(graph, src, dst, |e| e.length_m)
}

/// The fastest path's length at the vehicle speed (metres): a segment with
/// a lower speed limit counts longer ([`AmhsEdge::travel_m`]). Equal to
/// [`shortest_path_m`], to the last bit, on a graph without limits.
pub fn travel_path_m(graph: &AmhsGraph, src: &str, dst: &str) -> f64 {
    path_m(graph, src, dst, |e| e.travel_m(graph.vehicle_speed_m_s))
}

fn path_m(graph: &AmhsGraph, src: &str, dst: &str, weight: impl Fn(&AmhsEdge) -> f64) -> f64 {
    let mut adj: HashMap<&str, Vec<(&str, f64)>> = HashMap::new();
    for e in &graph.edges {
        adj.entry(&e.src).or_default().push((&e.dst, weight(e)));
    }
    let mut best: HashMap<&str, f64> = HashMap::from([(src, 0.0)]);
    let mut heap = BinaryHeap::from([Reverse(Item(0.0, src))]);
    while let Some(Reverse(Item(d, n))) = heap.pop() {
        if n == dst {
            return d;
        }
        if d > best.get(n).copied().unwrap_or(f64::INFINITY) {
            continue;
        }
        for &(m, w) in adj.get(n).map(Vec::as_slice).unwrap_or_default() {
            let nd = d + w;
            if nd < best.get(m).copied().unwrap_or(f64::INFINITY) {
                best.insert(m, nd);
                heap.push(Reverse(Item(nd, m)));
            }
        }
    }
    f64::INFINITY
}

/// The edges (indices into `graph.edges`) of a fastest path from `src` to
/// `dst` ([`travel_path_m`]), in order; empty when they are the same node,
/// `None` if unreachable.
pub fn shortest_path_edges(graph: &AmhsGraph, src: &str, dst: &str) -> Option<Vec<usize>> {
    let mut adj: HashMap<&str, Vec<(&str, f64, usize)>> = HashMap::new();
    for (k, e) in graph.edges.iter().enumerate() {
        adj.entry(&e.src).or_default().push((&e.dst, e.travel_m(graph.vehicle_speed_m_s), k));
    }
    let mut best: HashMap<&str, (f64, Option<usize>)> = HashMap::from([(src, (0.0, None))]);
    let mut heap = BinaryHeap::from([Reverse(Item(0.0, src))]);
    while let Some(Reverse(Item(d, n))) = heap.pop() {
        if n == dst {
            let mut path = Vec::new();
            let mut at = n;
            while let Some(&(_, Some(k))) = best.get(at) {
                path.push(k);
                at = &graph.edges[k].src;
            }
            path.reverse();
            return Some(path);
        }
        if d > best.get(n).map_or(f64::INFINITY, |b| b.0) {
            continue;
        }
        for &(m, w, k) in adj.get(n).map(Vec::as_slice).unwrap_or_default() {
            let nd = d + w;
            if nd < best.get(m).map_or(f64::INFINITY, |b| b.0) {
                best.insert(m, (nd, Some(k)));
                heap.push(Reverse(Item(nd, m)));
            }
        }
    }
    None
}

/// Minutes to move a lot from one bay's port to another's, handling included
/// (and [`AmhsGraph::ramp_min`] with an acceleration).
pub fn travel_time_min(graph: &AmhsGraph, src_bay: &str, dst_bay: &str, handling_min: f64) -> f64 {
    if src_bay == dst_bay {
        return handling_min;
    }
    let d = travel_path_m(graph, &format!("port-{src_bay}"), &format!("port-{dst_bay}"));
    handling_min + d / graph.vehicle_speed_m_s / 60.0 + graph.ramp_min(d)
}
