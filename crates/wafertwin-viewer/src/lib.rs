//! wafertwin-viewer (M8): export a scene for the web viewer.
//!
//! Writes `scene.json` (bays, tools, rails, tool-state, lot-move and, with
//! vehicle contention or intrabay vehicles, vehicle-run timelines)
//! that `apps/viewer/index.html` plays back in 3D.
//!
//! Port of the Python reference `wafertwin.viewer`; `scene.json` is identical
//! byte for byte (checked by `tests/parity.rs`). As there, a tool's equipment
//! type is looked up by its tool group id.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use serde::Serialize;
use wafertwin_amhs::{shortest_path_edges, travel_path_m};
use wafertwin_core::plugins::{ExportContext, ViewerBackend};
use wafertwin_core::{AmhsGraph, Bay, CoreError, EventKind, Layout, NodeKind, Registry, SimEvent};
use wafertwin_numeric::py_json::{self, Style};
use wafertwin_numeric::py_round;

/// One tool in the scene. `w` is the footprint depth and `d` its width (the viewer's axes).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SceneTool {
    /// Tool id.
    pub id: String,
    /// Tool group id.
    pub group: String,
    /// Position (m).
    pub x: f64,
    /// Position (m).
    pub y: f64,
    /// Extent along x (m).
    pub w: f64,
    /// Extent along y (m).
    pub d: f64,
    /// Height (m).
    pub h: f64,
}

/// What `scene.json` holds.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Scene<'a> {
    /// The layout's bays.
    pub bays: &'a [Bay],
    /// Tools with their boxes.
    pub tools: Vec<SceneTool>,
    /// Rail segments `[x0, y0, x1, y1]`.
    pub rails: Vec<[f64; 4]>,
    /// Tool states `[t, tool_id, state]`, t rounded to 0.01 min.
    pub states: Vec<(f64, Option<&'a str>, Option<&'a str>)>,
    /// Lot moves between bay centers `[t0, t1, x0, y0, x1, y1]`.
    pub moves: Vec<[f64; 6]>,
    /// Per AMHS vehicle (with vehicle contention), its runs between bay
    /// centers `[t0, t1, x0, y0, x1, y1, loaded]` (loaded 1, empty 0); between
    /// runs it stands where the last one ended. Absent without vehicles.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub vehicles: BTreeMap<&'a str, Vec<[f64; 7]>>,
    /// Stockers of the AMHS graph `[name, x, y]` (their port); absent without any.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub stockers: Vec<(&'a str, f64, f64)>,
    /// Per intrabay vehicle (`Scenario::intrabay_vehicles`), its runs
    /// `[t0, t1, loaded, [[x, y], ...]]` along the rail (loaded 1, empty 0);
    /// between runs it stands where the last one ended. Absent without them.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub intrabay_vehicles: BTreeMap<&'a str, Vec<IbRun>>,
}

/// An intrabay vehicle's run: start and end minute, loaded (1) or empty (0),
/// and the rail nodes it passes `[x, y]`.
pub type IbRun = (f64, f64, f64, Vec<[f64; 2]>);

/// Minutes of a ride along the rail and the rail nodes it passes.
type Leg = (f64, Vec<[f64; 2]>);

/// Intrabay vehicles' runs from `intrabay_move` events. A ride starts at the
/// event: the vehicle drives empty from where it stands to the ride's start
/// and then carries the lot, as long as the simulator takes for the rail
/// distance (speed limits and acceleration included), handling at the end.
/// A ride is inward (from the bay the lot was moved to, to the tool's load
/// port) after the lot's track-in, outward (to the port of the tool's bay)
/// after its track-out. With intrabay blocking the loaded run ends at the
/// ride's `intrabay_arrive`.
fn intrabay_runs<'a>(events: &'a [SimEvent], amhs: &AmhsGraph) -> BTreeMap<&'a str, Vec<IbRun>> {
    let mut runs: BTreeMap<&str, Vec<IbRun>> = BTreeMap::new();
    if !events.iter().any(|e| e.kind == EventKind::IntrabayMove) {
        return runs;
    }
    let pts: HashMap<&str, [f64; 2]> = amhs.nodes.iter().map(|n| (n.id.as_str(), [n.x_m, n.y_m])).collect();
    let port: HashMap<&str, &str> = amhs
        .nodes
        .iter()
        .filter(|n| n.kind == NodeKind::Port)
        .filter_map(|n| Some((n.tool_id.as_deref()?, n.id.as_str())))
        .collect();
    let per_min = amhs.vehicle_speed_m_s * 60.0;
    let mut legs: HashMap<(String, String), Leg> = HashMap::new();
    let mut leg = |from: &str, to: &str| -> Leg {
        legs.entry((from.to_owned(), to.to_owned()))
            .or_insert_with(|| {
                let d = travel_path_m(amhs, from, to);
                let minutes = if d.is_finite() && from != to { d / per_min + amhs.ramp_min(d) } else { 0.0 };
                let mut line: Vec<[f64; 2]> = pts.get(from).copied().into_iter().collect();
                for k in shortest_path_edges(amhs, from, to).unwrap_or_default() {
                    line.extend(pts.get(amhs.edges[k].dst.as_str()).copied());
                }
                (minutes, line)
            })
            .clone()
    };
    // per lot: the bay it was last moved to and whether it is in at a tool;
    // per vehicle: the rail node it stands at
    let mut lot_bay: HashMap<&str, &str> = HashMap::new();
    let mut lot_in: HashMap<&str, bool> = HashMap::new();
    let mut at: HashMap<&str, String> = HashMap::new();
    for e in events {
        let lot = e.lot_id.as_deref();
        match e.kind {
            EventKind::MoveEnd => {
                if let (Some(l), Some(b)) = (lot, e.location.as_deref()) {
                    lot_bay.insert(l, b);
                }
            }
            EventKind::TrackIn | EventKind::TrackOut => {
                if let Some(l) = lot {
                    lot_in.insert(l, e.kind == EventKind::TrackIn);
                }
            }
            EventKind::IntrabayMove => {
                let (Some(v), Some(l), Some(tool), Some(bay)) =
                    (e.vehicle_id.as_deref(), lot, e.tool_id.as_deref(), e.location.as_deref())
                else {
                    continue;
                };
                let Some(&tool_port) = port.get(tool) else { continue };
                let own = format!("port-{bay}");
                let (src, dst) = if lot_in.get(l).copied().unwrap_or(true) {
                    (lot_bay.get(l).map_or_else(|| own.clone(), |b| format!("port-{b}")), tool_port.to_owned())
                } else {
                    (tool_port.to_owned(), own.clone())
                };
                let from = at.get(v).cloned().unwrap_or(own);
                let list = runs.entry(v).or_default();
                let (empty, line) = leg(&from, &src);
                let t1 = e.t + empty;
                if empty > 0.0 {
                    list.push((py_round(e.t, 2), py_round(t1, 2), 0.0, line));
                }
                let (loaded, line) = leg(&src, &dst);
                list.push((py_round(t1, 2), py_round(t1 + loaded, 2), 1.0, line));
                at.insert(v, dst);
            }
            EventKind::IntrabayArrive => {
                // blocked on the way: the loaded run ends at the arrival
                if let Some(run) = e.vehicle_id.as_deref().and_then(|v| runs.get_mut(v)).and_then(|r| r.last_mut()) {
                    run.1 = py_round(e.t, 2).max(run.0);
                }
            }
            _ => {}
        }
    }
    runs
}

/// A vehicle's loaded run under way: (vehicle, start, pickup bay center if known).
type LoadedRun<'a> = (&'a str, f64, Option<(f64, f64)>);

/// The scene of a layout and its events.
pub fn scene<'a>(layout: &'a Layout, events: &'a [SimEvent], ctx: &ExportContext<'a>) -> Scene<'a> {
    let stockers: Vec<(&str, f64, f64)> = ctx.amhs.map_or_else(Vec::new, |a| {
        a.nodes
            .iter()
            .filter(|n| n.kind == NodeKind::Stocker)
            .filter_map(|n| Some((n.id.strip_prefix("port-")?, n.x_m, n.y_m)))
            .collect()
    });
    let mut bay_center: HashMap<&str, (f64, f64)> =
        layout.bays.iter().map(|b| (b.id.as_str(), (b.x_m + b.width_m / 2.0, 0.0))).collect();
    for &(name, x, y) in &stockers {
        bay_center.entry(name).or_insert((x, y));
    }
    let tools = layout
        .placements
        .iter()
        .map(|p| {
            let eq = ctx.equipment.get(&p.tool_group);
            let (w, d) = eq.map_or((2.0, 3.0), |e| e.footprint_m);
            SceneTool {
                id: p.tool_id.clone(),
                group: p.tool_group.clone(),
                x: p.x_m,
                y: p.y_m,
                w: d,
                d: w,
                h: eq.map_or(2.5, |e| e.height_m),
            }
        })
        .collect();
    let mut states = Vec::new();
    let mut moves = Vec::new();
    let mut open_moves: HashMap<Option<&str>, (f64, Option<&str>)> = HashMap::new();
    let mut vehicles: BTreeMap<&str, Vec<[f64; 7]>> = BTreeMap::new();
    // where each vehicle last delivered, and the loaded run under way per lot;
    // a lot fetched from the line's start (no bay) is drawn from its destination
    let mut parked: HashMap<&str, (f64, f64)> = HashMap::new();
    let mut loaded: HashMap<Option<&str>, LoadedRun<'_>> = HashMap::new();
    for e in events {
        if let Some(v) = e.vehicle_id.as_deref() {
            let at = e.location.as_deref().and_then(|s| bay_center.get(s)).copied();
            match (e.kind, at) {
                (EventKind::MoveStart, _) => {
                    if let (Some(at), Some(&from)) = (at, parked.get(v)) {
                        // the empty run to the lot, from where the vehicle last delivered
                        let t0 = e.t - e.value.unwrap_or(0.0);
                        if e.t > t0 {
                            let run = [py_round(t0, 2), py_round(e.t, 2), from.0, from.1, at.0, at.1, 0.0];
                            vehicles.entry(v).or_default().push(run);
                        }
                    }
                    loaded.insert(e.lot_id.as_deref(), (v, e.t, at));
                }
                (EventKind::MoveEnd, Some(at)) => {
                    if let Some((v0, t0, from)) = loaded.remove(&e.lot_id.as_deref()) {
                        let from = from.unwrap_or(at);
                        let run = [py_round(t0, 2), py_round(e.t, 2), from.0, from.1, at.0, at.1, 1.0];
                        vehicles.entry(v0).or_default().push(run);
                        parked.insert(v0, at);
                    }
                }
                _ => {}
            }
        }
        match e.kind {
            EventKind::ToolState => states.push((py_round(e.t, 2), e.tool_id.as_deref(), e.state.as_deref())),
            EventKind::MoveStart => {
                open_moves.insert(e.lot_id.as_deref(), (e.t, e.location.as_deref()));
            }
            EventKind::MoveEnd => {
                if let Some((t0, src)) = open_moves.remove(&e.lot_id.as_deref()) {
                    let a = src.and_then(|s| bay_center.get(s));
                    let b = e.location.as_deref().and_then(|s| bay_center.get(s));
                    if let (Some(a), Some(b)) = (a, b) {
                        moves.push([py_round(t0, 2), py_round(e.t, 2), a.0, a.1, b.0, b.1]);
                    }
                }
            }
            _ => {}
        }
    }
    let rails = ctx.amhs.map_or_else(Vec::new, |amhs| {
        let pts: HashMap<&str, (f64, f64)> = amhs.nodes.iter().map(|n| (n.id.as_str(), (n.x_m, n.y_m))).collect();
        amhs.edges
            .iter()
            .map(|e| {
                let (a, b) = (pts[e.src.as_str()], pts[e.dst.as_str()]);
                [a.0, a.1, b.0, b.1]
            })
            .collect()
    });
    let intrabay_vehicles = ctx.amhs.map_or_else(BTreeMap::new, |amhs| intrabay_runs(events, amhs));
    Scene { bays: &layout.bays, tools, rails, states, moves, vehicles, stockers, intrabay_vehicles }
}

/// `scene.json` text, as Python's `json.dumps(scene, separators=(",", ":"))` writes it.
pub fn scene_json<'a>(layout: &'a Layout, events: &'a [SimEvent], ctx: &ExportContext<'a>) -> String {
    py_json::to_string(&scene(layout, events, ctx), Style::Compact).expect("a scene serializes")
}

/// The `web` viewer backend: writes `scene.json`.
#[derive(Debug, Clone, Copy, Default)]
pub struct WebViewer;

impl WebViewer {
    /// Registry name.
    pub const NAME: &'static str = "web";
}

impl ViewerBackend for WebViewer {
    fn export(
        &self,
        layout: &Layout,
        events: &[SimEvent],
        out_dir: &Path,
        ctx: &ExportContext<'_>,
    ) -> Result<PathBuf, CoreError> {
        std::fs::create_dir_all(out_dir).map_err(|e| CoreError::io(out_dir, e))?;
        let path = out_dir.join("scene.json");
        std::fs::write(&path, scene_json(layout, events, ctx)).map_err(|e| CoreError::io(&path, e))?;
        Ok(path)
    }
}

/// Registers the built-in viewer.
pub fn register(registry: &mut Registry) {
    registry.viewers.register(WebViewer::NAME, |_| Ok(Box::new(WebViewer)));
}
