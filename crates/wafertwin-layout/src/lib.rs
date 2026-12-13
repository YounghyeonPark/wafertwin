//! wafertwin-layout (M5): place tool groups in bays, export a USD scene.
//!
//! Built-in solver `bay-grid`: one bay per tool group (a "job-shop" fab),
//! bays side by side across the cleanroom, tools in two facing rows when two
//! tool depths fit in the bay width, else in one row (a longer bay).
//! Solver `bay-rows` ([`BayRowsSolver`]): the same bays in as many rows as the
//! cleanroom's width needs, ordered by lot flow (pairwise-swap local search on
//! the flow-weighted AMHS distance) when the context has flows.
//! Solver `bay-spine` ([`BaySpineSolver`]): rows in pairs facing each other
//! across a central aisle (a spine) that one AMHS racetrack serves.
//! Register other solvers (RL, ...) in `Registry::layout_solvers`.
//!
//! Port of the Python reference `wafertwin.layout`, with one fix: Python always
//! uses two rows, so tools deeper than half the bay overlap (in the minifab:
//! FURNACE, LITHO, ETCH, CVD, CMP) while `issues` stays empty. Layouts whose
//! rows fit, and all `.usda` text, are identical to Python's (`tests/parity.rs`).

mod rows;
mod spine;
mod usd;

use wafertwin_core::plugins::{LayoutSolver, PluginConfig, PluginError, SolveContext, config_error};
use wafertwin_core::{Bay, Facing, Layout, Placement, Registry, SiteSpec, ToolGroup};
use wafertwin_numeric::{py_repr, py_round};

pub use rows::{BayRowsSolver, ROW_GAP_M, Rows, flow_distance_m};
pub use spine::{BaySpineSolver, SPINE_AISLE_M};
pub use usd::{LayoutError, SensorsOf, export_usda, usda_text};

/// Gap between tools along a row and at the bay ends (m).
pub const TOOL_GAP_M: f64 = 1.0;

/// Footprint (width, depth) used when the equipment type is unknown (m).
pub const DEFAULT_FOOTPRINT_M: (f64, f64) = (2.0, 3.0);

/// The `bay-grid` solver.
#[derive(Debug, Clone, Copy, Default)]
pub struct BayGridSolver;

impl BayGridSolver {
    /// Registry name.
    pub const NAME: &'static str = "bay-grid";
}

impl LayoutSolver for BayGridSolver {
    fn solve(&self, tool_groups: &[ToolGroup], site: &SiteSpec, ctx: &SolveContext<'_>) -> Layout {
        let mut bays = Vec::new();
        let mut placements = Vec::new();
        let mut issues = Vec::new();
        let pitch = site.bay_width_m + site.aisle_width_m;

        for (i, tg) in tool_groups.iter().enumerate() {
            let bay_x = i as f64 * pitch;
            bays.push(fill_bay(tg, bay_x, 0.0, Facing::South, site, ctx, &mut placements, &mut issues));
        }
        let total_w = tool_groups.len() as f64 * pitch;
        if total_w > site.cleanroom_width_m {
            issues.push(format!("bays need {total_w:.1} m width, cleanroom has {} m", py_repr(site.cleanroom_width_m)));
        }
        {
            let mut v = Layout::default();
            v.id = format!("layout-{}", site.id);
            v.site_id = site.id.clone();
            v.bays = bays;
            v.placements = placements;
            v.issues = issues;
            v
        }
    }
}

/// Length of the bay of `tg`: tools in two facing rows when both fit across
/// the bay, else in one; and the tools a row holds and the footprint.
fn bay_shape(tg: &ToolGroup, site: &SiteSpec, ctx: &SolveContext<'_>) -> (f64, u32, (f64, f64)) {
    let (w, d) = ctx.equipment.get(&tg.equipment_type).map_or(DEFAULT_FOOTPRINT_M, |eq| eq.footprint_m);
    // Two facing rows only if both fit across the bay; one row needs a longer bay.
    let rows = if 2.0 * d <= site.bay_width_m { 2.0 } else { 1.0 };
    let per_row = (f64::from(tg.count) / rows).ceil() as u32;
    (f64::from(per_row) * (w + TOOL_GAP_M) + TOOL_GAP_M, per_row, (w, d))
}

/// The bay of `tg` with its left edge at `bay_x` and its front (AMHS side)
/// at `front_y`, facing `faces` (south: the bay extends to higher y); its
/// tools, the first ones nearest the front, go into `placements`, constraint
/// violations into `issues`.
#[allow(clippy::too_many_arguments)]
fn fill_bay(
    tg: &ToolGroup,
    bay_x: f64,
    front_y: f64,
    faces: Facing,
    site: &SiteSpec,
    ctx: &SolveContext<'_>,
    placements: &mut Vec<Placement>,
    issues: &mut Vec<String>,
) -> Bay {
    let (length, per_row, (w, d)) = bay_shape(tg, site, ctx);
    let bay_y = if faces == Facing::North { front_y - length } else { front_y };
    let bay = {
        let mut v = Bay::default();
        v.id = format!("bay-{}", tg.id);
        v.x_m = bay_x;
        v.y_m = bay_y;
        v.width_m = site.bay_width_m;
        v.length_m = length;
        v.faces = faces;
        v
    };
    if d > site.bay_width_m {
        issues.push(format!("{}: tool depth {d:.1} m exceeds bay width {} m", bay.id, py_repr(site.bay_width_m)));
    }
    if length > site.cleanroom_length_m {
        issues.push(format!(
            "{}: length {length:.1} m exceeds cleanroom {} m",
            bay.id,
            py_repr(site.cleanroom_length_m)
        ));
    }
    for k in 0..tg.count {
        let (row, col) = (k / per_row, k % per_row);
        let x = bay_x + if row == 0 { d / 2.0 } else { site.bay_width_m - d / 2.0 };
        let from_front = TOOL_GAP_M + f64::from(col) * (w + TOOL_GAP_M) + w / 2.0;
        let y = if faces == Facing::North { front_y - from_front } else { bay_y + from_front };
        placements.push({
            let mut v = Placement::default();
            v.tool_id = format!("{}-{:02}", tg.id, k + 1);
            v.tool_group = tg.id.clone();
            v.bay = bay.id.clone();
            v.x_m = py_round(x, 3);
            v.y_m = py_round(y, 3);
            v.rotation_deg = if row == 0 { 90.0 } else { 270.0 };
            v
        });
    }
    bay
}

/// Registers the built-in solvers.
pub fn register(registry: &mut Registry) {
    registry.layout_solvers.register(BayGridSolver::NAME, |c| match c {
        PluginConfig::Null => Ok(Box::new(BayGridSolver)),
        _ => config_error("takes no settings"),
    });
    registry
        .layout_solvers
        .register(BayRowsSolver::NAME, |c| Ok(Box::new(BayRowsSolver { optimize: true, rows: rows_of(c)? })));
    registry
        .layout_solvers
        .register(BaySpineSolver::NAME, |c| Ok(Box::new(BaySpineSolver { optimize: true, rows: rows_of(c)? })));
}

/// The `rows` setting of `bay-rows` and `bay-spine`: `null` or `{"rows": R}`
/// with R a whole number >= 1, `"fewest"` or `"best"` ([`Rows`]).
fn rows_of(config: &PluginConfig) -> Result<Rows, String> {
    match config {
        PluginConfig::Null => Ok(Rows::Fewest),
        PluginConfig::Object(m) if m.keys().all(|k| k == "rows") => match m.get("rows") {
            None | Some(PluginConfig::Null) => Ok(Rows::Fewest),
            Some(PluginConfig::String(s)) if s == "fewest" => Ok(Rows::Fewest),
            Some(PluginConfig::String(s)) if s == "best" => Ok(Rows::Best),
            Some(v) => match v.as_u64() {
                Some(r) if r >= 1 => Ok(Rows::Fixed(r as usize)),
                _ => Err(format!("rows must be a whole number of at least 1, \"fewest\" or \"best\", not {v}")),
            },
        },
        _ => Err(format!("settings are {{\"rows\": R}}, not {config}")),
    }
}

/// Lays out `tool_groups` with the named solver from `registry`.
pub fn generate(
    tool_groups: &[ToolGroup],
    site: &SiteSpec,
    solver: &str,
    registry: &Registry,
    ctx: &SolveContext<'_>,
) -> Result<Layout, PluginError> {
    generate_with(tool_groups, site, solver, &PluginConfig::Null, registry, ctx)
}

/// [`generate`] with the solver's settings (e.g. `{"rows": 3}` for
/// `bay-rows` and `bay-spine`).
pub fn generate_with(
    tool_groups: &[ToolGroup],
    site: &SiteSpec,
    solver: &str,
    config: &PluginConfig,
    registry: &Registry,
    ctx: &SolveContext<'_>,
) -> Result<Layout, PluginError> {
    Ok(registry.layout_solvers.get_with(solver, config)?.solve(tool_groups, site, ctx))
}
