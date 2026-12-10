//! wafertwin-viewer (M8): export a scene for the web viewer.
//!
//! Writes `scene.json` (bays, tools, rails, tool-state and lot-move timelines)
//! that `apps/viewer/index.html` plays back in 3D.
//!
//! Port of the Python reference `wafertwin.viewer`; `scene.json` is identical
//! byte for byte (checked by `tests/parity.rs`). As there, a tool's equipment
//! type is looked up by its tool group id.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde::Serialize;
use wafertwin_core::plugins::{ExportContext, ViewerBackend};
use wafertwin_core::{Bay, CoreError, EventKind, Layout, Registry, SimEvent};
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
}

/// The scene of a layout and its events.
pub fn scene<'a>(layout: &'a Layout, events: &'a [SimEvent], ctx: &ExportContext<'_>) -> Scene<'a> {
    let bay_center: HashMap<&str, (f64, f64)> =
        layout.bays.iter().map(|b| (b.id.as_str(), (b.x_m + b.width_m / 2.0, 0.0))).collect();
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
    for e in events {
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
    Scene { bays: &layout.bays, tools, rails, states, moves }
}

/// `scene.json` text, as Python's `json.dumps(scene, separators=(",", ":"))` writes it.
pub fn scene_json(layout: &Layout, events: &[SimEvent], ctx: &ExportContext<'_>) -> String {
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
