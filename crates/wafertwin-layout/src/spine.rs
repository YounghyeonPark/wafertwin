//! The `bay-spine` solver: rows of bays in pairs facing a central aisle.

use wafertwin_core::plugins::{LayoutSolver, SolveContext};
use wafertwin_core::{Facing, Layout, SiteSpec, ToolGroup};
use wafertwin_numeric::py_repr;

use crate::rows::{ROW_GAP_M, Rows, choose_rows, optimize};
use crate::{bay_shape, fill_bay};

/// Width of a spine's central aisle between the facing bay fronts (m): room
/// for the two legs of its AMHS racetrack (`wafertwin_amhs::FRONT_Y` from
/// each front).
pub const SPINE_AISLE_M: f64 = 6.0;

/// Bays in rows across the cleanroom, as many a row as its width holds, the
/// rows in pairs facing each other across a [`SPINE_AISLE_M`] aisle (a
/// spine): the first row of a pair faces north (its fronts at the aisle's
/// lower edge), the second south. Spines follow each other [`ROW_GAP_M`]
/// apart, back to back; an odd last row is a spine with one side.
/// `wafertwin_amhs::build_loop` lays a racetrack along each aisle (east past
/// the north-facing bays, west past the south-facing ones, crossovers at
/// every bay column), joined by trunks at the west and east ends. With
/// `optimize` and flows in the context, the groups are ordered as in
/// `bay-rows`.
#[derive(Debug, Clone, Copy, Default)]
pub struct BaySpineSolver {
    /// Order the bays by lot flow (else in the order of the tool groups).
    pub optimize: bool,
    /// How many rows of bays (even counts pair every row).
    pub rows: Rows,
}

impl BaySpineSolver {
    /// Registry name.
    pub const NAME: &'static str = "bay-spine";
}

impl LayoutSolver for BaySpineSolver {
    fn solve(&self, tool_groups: &[ToolGroup], site: &SiteSpec, ctx: &SolveContext<'_>) -> Layout {
        let n = tool_groups.len();
        let pitch = site.bay_width_m + site.aisle_width_m;
        let per_row = ((site.cleanroom_width_m / pitch).floor() as usize).clamp(1, n.max(1));
        choose_rows(self.rows, n, n.div_ceil(per_row), ctx.flows, |rows| self.lay(rows, tool_groups, site, ctx))
    }
}

impl BaySpineSolver {
    /// The layout in `rows` rows, and whether its bays fit the cleanroom.
    fn lay(&self, rows: usize, tool_groups: &[ToolGroup], site: &SiteSpec, ctx: &SolveContext<'_>) -> (Layout, bool) {
        let n = tool_groups.len();
        let pitch = site.bay_width_m + site.aisle_width_m;
        let rows = rows.max(1);
        let per_row = n.div_ceil(rows).max(1); // spread evenly over the rows
        let longest = tool_groups.iter().map(|tg| bay_shape(tg, site, ctx).0).fold(0.0, f64::max);
        let spine_pitch = 2.0 * longest + SPINE_AISLE_M + ROW_GAP_M;
        // left edge x, front y and facing of slot k
        let slot = |k: usize| {
            let (row, col) = (k / per_row, k % per_row);
            let base = (row / 2) as f64 * spine_pitch + longest;
            if row % 2 == 0 {
                (col as f64 * pitch, base, Facing::North)
            } else {
                (col as f64 * pitch, base + SPINE_AISLE_M, Facing::South)
            }
        };
        let slots: Vec<_> = (0..n).map(slot).collect();
        let order = if self.optimize && !ctx.flows.is_empty() && n > 2 {
            optimize(tool_groups, ctx.flows, &slots, site, longest)
        } else {
            (0..n).collect()
        };

        let (mut bays, mut placements, mut issues) = (Vec::new(), Vec::new(), Vec::new());
        for (k, &g) in order.iter().enumerate() {
            let (x, front, faces) = slots[k];
            bays.push(fill_bay(&tool_groups[g], x, front, faces, site, ctx, &mut placements, &mut issues));
        }
        let width = per_row as f64 * pitch;
        if width > site.cleanroom_width_m {
            issues.push(format!("bays need {width:.1} m width, cleanroom has {} m", py_repr(site.cleanroom_width_m)));
        }
        let last = if rows % 2 == 0 { 2.0 * longest + SPINE_AISLE_M } else { longest };
        let length = ((rows - 1) / 2) as f64 * spine_pitch + last;
        if rows > 1 && length > site.cleanroom_length_m {
            issues.push(format!(
                "{rows} rows of bays need {length:.1} m length, cleanroom has {} m",
                py_repr(site.cleanroom_length_m)
            ));
        }
        let fits = width <= site.cleanroom_width_m && length <= site.cleanroom_length_m;
        (
            {
                let mut v = Layout::default();
                v.id = format!("layout-{}", site.id);
                v.site_id = site.id.clone();
                v.bays = bays;
                v.placements = placements;
                v.issues = issues;
                v
            },
            fits,
        )
    }
}
