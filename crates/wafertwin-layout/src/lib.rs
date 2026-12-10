//! wafertwin-layout (M5): place tool groups in bays, export a USD scene.
//!
//! Built-in solver `bay-grid`: one bay per tool group (a "job-shop" fab),
//! bays side by side across the cleanroom, tools in two facing rows when two
//! tool depths fit in the bay width, else in one row (a longer bay).
//! Register smarter solvers (optimisation, RL) in `Registry::layout_solvers`.
//!
//! Port of the Python reference `wafertwin.layout`, with one fix: Python always
//! uses two rows, so tools deeper than half the bay overlap (in the minifab:
//! FURNACE, LITHO, ETCH, CVD, CMP) while `issues` stays empty. Layouts whose
//! rows fit, and all `.usda` text, are identical to Python's (`tests/parity.rs`).

mod usd;

use wafertwin_core::plugins::{LayoutSolver, PluginError, SolveContext};
use wafertwin_core::{Bay, Layout, Placement, Registry, SiteSpec, ToolGroup};
use wafertwin_numeric::{py_repr, py_round};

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
            let (w, d) = ctx.equipment.get(&tg.equipment_type).map_or(DEFAULT_FOOTPRINT_M, |eq| eq.footprint_m);
            // Two facing rows only if both fit across the bay; one row needs a longer bay.
            let rows = if 2.0 * d <= site.bay_width_m { 2.0 } else { 1.0 };
            let per_row = (f64::from(tg.count) / rows).ceil() as u32;
            let length = f64::from(per_row) * (w + TOOL_GAP_M) + TOOL_GAP_M;
            let bay =
                Bay { id: format!("bay-{}", tg.id), x_m: bay_x, y_m: 0.0, width_m: site.bay_width_m, length_m: length };
            if d > site.bay_width_m {
                issues.push(format!(
                    "{}: tool depth {d:.1} m exceeds bay width {} m",
                    bay.id,
                    py_repr(site.bay_width_m)
                ));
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
                let y = TOOL_GAP_M + f64::from(col) * (w + TOOL_GAP_M) + w / 2.0;
                placements.push(Placement {
                    tool_id: format!("{}-{:02}", tg.id, k + 1),
                    tool_group: tg.id.clone(),
                    bay: bay.id.clone(),
                    x_m: py_round(x, 3),
                    y_m: py_round(y, 3),
                    rotation_deg: if row == 0 { 90.0 } else { 270.0 },
                });
            }
            bays.push(bay);
        }
        let total_w = tool_groups.len() as f64 * pitch;
        if total_w > site.cleanroom_width_m {
            issues.push(format!("bays need {total_w:.1} m width, cleanroom has {} m", py_repr(site.cleanroom_width_m)));
        }
        Layout { id: format!("layout-{}", site.id), site_id: site.id.clone(), bays, placements, issues }
    }
}

/// Registers the built-in solver.
pub fn register(registry: &mut Registry) {
    registry.layout_solvers.register(BayGridSolver::NAME, |_| Ok(Box::new(BayGridSolver)));
}

/// Lays out `tool_groups` with the named solver from `registry`.
pub fn generate(
    tool_groups: &[ToolGroup],
    site: &SiteSpec,
    solver: &str,
    registry: &Registry,
    ctx: &SolveContext<'_>,
) -> Result<Layout, PluginError> {
    Ok(registry.layout_solvers.get(solver)?.solve(tool_groups, site, ctx))
}
