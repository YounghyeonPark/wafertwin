//! wafertwin-amhs (M6): build the OHT network and route on it.
//!
//! Built-in network: a one-way interbay loop running past the front of every
//! bay, with one port per bay. [`add_stocker`] puts a stocker on its front
//! leg. Vehicle dispatching (contention) runs in wafertwin-sim; intrabay
//! rails are the next thing to add.

use std::cmp::{Ordering, Reverse};
use std::collections::{BinaryHeap, HashMap};

use wafertwin_core::{AmhsEdge, AmhsGraph, AmhsNode, Layout, NodeKind};
use wafertwin_numeric::{math, py_round};

/// y of the loop's front leg (metres; bays start at y = 0).
pub const FRONT_Y: f64 = -2.0;
/// y of the loop's return leg.
pub const BACK_Y: f64 = -4.0;
/// Load and unload time added to every move, in minutes.
pub const HANDLING_MIN: f64 = 1.0;

fn node(id: String, x_m: f64, y_m: f64, kind: NodeKind) -> AmhsNode {
    AmhsNode { id, x_m, y_m, kind, tool_id: None }
}

fn edge(src: &AmhsNode, dst: &AmhsNode, length_m: f64) -> AmhsEdge {
    AmhsEdge { src: src.id.clone(), dst: dst.id.clone(), length_m }
}

/// Distance rounded to millimetres, as the Python reference does.
fn dist(a: &AmhsNode, b: &AmhsNode) -> f64 {
    // CPython's math.hypot is not libm's hypot; on this axis-aligned loop
    // one of the two terms is always 0 and both return |other| exactly.
    py_round(math::hypot(a.x_m - b.x_m, a.y_m - b.y_m), 3)
}

/// One-way loop along the bay fronts with a spur to each bay's port.
pub fn build_loop(layout: &Layout, speed_m_s: f64, vehicles: u32) -> AmhsGraph {
    let id = format!("amhs-{}", layout.id);
    let mut bays: Vec<_> = layout.bays.iter().collect();
    bays.sort_by(|a, b| a.x_m.total_cmp(&b.x_m)); // stable, like Python's sorted()
    if bays.is_empty() {
        // The Python reference returns the schema defaults here, not the arguments.
        return AmhsGraph { id, nodes: vec![], edges: vec![], vehicle_speed_m_s: 3.0, vehicles: 10 };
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
    AmhsGraph { id, nodes, edges, vehicle_speed_m_s: speed_m_s, vehicles }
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
pub fn add_stocker(graph: &AmhsGraph, name: &str, x_m: f64) -> Result<AmhsGraph, StockerError> {
    let port_id = format!("port-{name}");
    if graph.nodes.iter().any(|n| n.id == port_id) {
        return Err(StockerError::Exists(port_id));
    }
    let mut g = graph.clone();
    let pos = |g: &AmhsGraph, id: &str| g.nodes.iter().position(|n| n.id == id);
    let left = pos(&g, "j-return-left").ok_or(StockerError::NotALoop("j-return-left"))?;
    let right = pos(&g, "j-return-right").ok_or(StockerError::NotALoop("j-return-right"))?;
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
    if x_m < first.x_m {
        // move the return leg's left end out to the stocker
        without(&mut g, "j-return-left", &first.id);
        g.nodes[left].x_m = x_m;
        let l = g.nodes[left].clone();
        g.edges.push(edge(&l, &j, dist(&l, &j)));
        g.edges.push(edge(&j, &first, dist(&j, &first)));
    } else if x_m > last.x_m {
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
    let (l, r) = (g.nodes[left].clone(), g.nodes[right].clone());
    for e in g.edges.iter_mut().filter(|e| e.src == r.id && e.dst == l.id) {
        e.length_m = dist(&r, &l);
    }
    g.edges.push(edge(&j, &p, FRONT_Y.abs()));
    g.edges.push(edge(&p, &j, FRONT_Y.abs()));
    g.nodes.push(j);
    g.nodes.push(p);
    Ok(g)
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

/// Dijkstra on the directed rail graph; infinity if unreachable.
///
/// Same algorithm and tie-breaking as the Python reference, so the distance is
/// summed along the same path and equal to the last bit.
pub fn shortest_path_m(graph: &AmhsGraph, src: &str, dst: &str) -> f64 {
    let mut adj: HashMap<&str, Vec<(&str, f64)>> = HashMap::new();
    for e in &graph.edges {
        adj.entry(&e.src).or_default().push((&e.dst, e.length_m));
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

/// Minutes to move a lot from one bay's port to another's, handling included.
pub fn travel_time_min(graph: &AmhsGraph, src_bay: &str, dst_bay: &str, handling_min: f64) -> f64 {
    if src_bay == dst_bay {
        return handling_min;
    }
    let d = shortest_path_m(graph, &format!("port-{src_bay}"), &format!("port-{dst_bay}"));
    handling_min + d / graph.vehicle_speed_m_s / 60.0
}
