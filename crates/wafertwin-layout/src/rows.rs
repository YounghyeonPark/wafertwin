//! The `bay-rows` solver: bays in rows, ordered by lot flow.

use std::collections::HashMap;

use wafertwin_amhs::{build_loop, shortest_path_m};
use wafertwin_core::plugins::{LayoutSolver, SolveContext};
use wafertwin_core::{Bay, Facing, Layout, SiteSpec, ToolGroup};
use wafertwin_numeric::{PyRandom, py_repr};

use crate::{bay_shape, fill_bay};

/// Space between the back of one row of bays and the front of the next (m):
/// room for the next row's AMHS lane (`wafertwin_amhs::FRONT_Y` in front of it).
pub const ROW_GAP_M: f64 = 5.0;

/// Passes of the swap search at most.
const MAX_PASSES: usize = 50;

/// Simulated annealing after the swap search: runs (each from the best
/// layout so far, its own random stream), swaps tried per group and run,
/// and the final temperature as a share of the first.
const ANNEAL_RUNS: u64 = 4;
const ANNEAL_MOVES_PER_GROUP: usize = 4000;
const ANNEAL_COOLING_TO: f64 = 1e-3;

/// How many rows of bays `bay-rows` and `bay-spine` lay out.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Rows {
    /// As few as the cleanroom's width allows.
    #[default]
    Fewest,
    /// This many (more rows: narrower and longer), as far as an even
    /// spread allows: the bays go `ceil(groups / rows)` a row, so 20 groups
    /// in 6 rows take 5.
    Fixed(usize),
    /// Of the row counts whose bays fit the cleanroom, the one with the
    /// least flow distance ([`flow_distance_m`]; fewer rows on a tie), else
    /// as few as the width allows.
    Best,
}

/// The layout `lay(rows)` for the row count `choice` asks for; `lay` also
/// says whether its bays fit the cleanroom.
pub(crate) fn choose_rows(
    choice: Rows,
    n: usize,
    fewest: usize,
    flows: &[(String, String, f64)],
    lay: impl Fn(usize) -> (Layout, bool),
) -> Layout {
    let n = n.max(1);
    match choice {
        Rows::Fewest => lay(fewest).0,
        Rows::Fixed(r) => lay(r.clamp(1, n)).0,
        Rows::Best => {
            let mut best: Option<(f64, Layout)> = None;
            for r in 1..=n {
                if n.div_ceil(n.div_ceil(r)) != r {
                    continue; // the same rows as a smaller count
                }
                let (layout, fits) = lay(r);
                if !fits {
                    continue;
                }
                let d = flow_distance_m(&layout, flows);
                if best.as_ref().is_none_or(|(b, _)| d < *b - 1e-9 * b.abs().max(1.0)) {
                    best = Some((d, layout));
                }
            }
            best.map_or_else(|| lay(fewest).0, |(_, l)| l)
        }
    }
}

/// Bays side by side in rows across the cleanroom: as many bays a row as
/// its width holds, rows one behind the other (each [`ROW_GAP_M`] behind the
/// longest bay), every bay's front (AMHS side) towards lower y. With
/// `optimize` and flows in the context, groups swap slots while that
/// shortens the flow-weighted distance between their ports on the loop
/// `wafertwin_amhs::build_loop` lays through the rows.
#[derive(Debug, Clone, Copy, Default)]
pub struct BayRowsSolver {
    /// Order the bays by lot flow (else in the order of the tool groups).
    pub optimize: bool,
    /// How many rows of bays.
    pub rows: Rows,
}

impl BayRowsSolver {
    /// Registry name.
    pub const NAME: &'static str = "bay-rows";
}

impl LayoutSolver for BayRowsSolver {
    fn solve(&self, tool_groups: &[ToolGroup], site: &SiteSpec, ctx: &SolveContext<'_>) -> Layout {
        let n = tool_groups.len();
        let pitch = site.bay_width_m + site.aisle_width_m;
        let per_row = ((site.cleanroom_width_m / pitch).floor() as usize).clamp(1, n.max(1));
        choose_rows(self.rows, n, n.div_ceil(per_row), ctx.flows, |rows| self.lay(rows, tool_groups, site, ctx))
    }
}

impl BayRowsSolver {
    /// The layout in `rows` rows, and whether its bays fit the cleanroom.
    fn lay(&self, rows: usize, tool_groups: &[ToolGroup], site: &SiteSpec, ctx: &SolveContext<'_>) -> (Layout, bool) {
        let n = tool_groups.len();
        let pitch = site.bay_width_m + site.aisle_width_m;
        let rows = rows.max(1);
        let per_row = n.div_ceil(rows).max(1); // spread evenly over the rows
        let longest = tool_groups.iter().map(|tg| bay_shape(tg, site, ctx).0).fold(0.0, f64::max);
        let row_pitch = longest + ROW_GAP_M;
        let slot = |k: usize| ((k % per_row) as f64 * pitch, (k / per_row) as f64 * row_pitch);

        let order = if self.optimize && !ctx.flows.is_empty() && n > 2 {
            let slots: Vec<_> = (0..n).map(|k| (slot(k).0, slot(k).1, Facing::South)).collect();
            optimize(tool_groups, ctx.flows, &slots, site, longest)
        } else {
            (0..n).collect()
        };

        let (mut bays, mut placements, mut issues) = (Vec::new(), Vec::new(), Vec::new());
        for (k, &g) in order.iter().enumerate() {
            let (x, y) = slot(k);
            bays.push(fill_bay(&tool_groups[g], x, y, Facing::South, site, ctx, &mut placements, &mut issues));
        }
        let width = per_row as f64 * pitch;
        if width > site.cleanroom_width_m {
            issues.push(format!("bays need {width:.1} m width, cleanroom has {} m", py_repr(site.cleanroom_width_m)));
        }
        let length = (rows - 1) as f64 * row_pitch + longest;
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

/// Group of each slot (`order[slot] = group`; a slot is its bay's left edge x,
/// front y and facing): pairwise swaps that shorten
/// the flow-weighted port-to-port distance (first improvement first), from
/// two starts: the groups' order, and the groups strung along the loop by
/// following the heaviest flows. The better result wins (the first on a
/// tie). Then simulated annealing (seeded, so the same inputs give the same
/// layout) from the best, polished by swaps, replaces it where it is
/// shorter.
pub(crate) fn optimize(
    groups: &[ToolGroup],
    flows: &[(String, String, f64)],
    slots: &[(f64, f64, Facing)],
    site: &SiteSpec,
    longest: f64,
) -> Vec<usize> {
    let n = groups.len();
    // distances between the slots' ports on the loop through empty bays of the longest length
    let dummy = {
        let mut v_ = Layout::default();
        v_.id = "slots".into();
        v_.site_id = site.id.clone();
        v_.bays = slots
            .iter()
            .enumerate()
            .map(|(k, &(x, front, faces))| {
                let mut v = Bay::default();
                v.id = format!("s{k}");
                v.x_m = x;
                v.y_m = if faces == Facing::North { front - longest } else { front };
                v.width_m = site.bay_width_m;
                v.length_m = longest;
                v.faces = faces;
                v
            })
            .collect();
        v_.placements = vec![];
        v_.issues = vec![];
        v_
    };
    let graph = build_loop(&dummy, 1.0, 1);
    let ports: Vec<String> = (0..n).map(|k| format!("port-s{k}")).collect();
    let d: Vec<Vec<f64>> = (0..n)
        .map(|a| (0..n).map(|b| if a == b { 0.0 } else { shortest_path_m(&graph, &ports[a], &ports[b]) }).collect())
        .collect();

    let index: HashMap<&str, usize> = groups.iter().enumerate().map(|(i, g)| (g.id.as_str(), i)).collect();
    let mut f = vec![vec![0.0; n]; n];
    for (a, b, lots) in flows {
        if let (Some(&i), Some(&j)) = (index.get(a.as_str()), index.get(b.as_str())) {
            f[i][j] += lots;
        }
    }
    let cost = |pos: &[usize]| {
        let mut c = 0.0;
        for a in 0..n {
            for b in 0..n {
                c += f[a][b] * d[pos[a]][pos[b]];
            }
        }
        c
    };
    let starts = [(0..n).collect::<Vec<_>>(), greedy(&f, &d)];
    let mut best: Option<(f64, Vec<usize>)> = None;
    for start in starts {
        let pos = swaps(start, &f, &d);
        let c = cost(&pos);
        if best.as_ref().is_none_or(|(b, _)| c < *b - 1e-9 * b.abs().max(1.0)) {
            best = Some((c, pos));
        }
    }
    let (mut best_cost, mut pos) = best.expect("two starts");
    for run in 0..ANNEAL_RUNS {
        let tried = swaps(anneal(pos.clone(), &f, &d, run), &f, &d);
        let c = cost(&tried);
        if c < best_cost - 1e-9 * best_cost.abs().max(1.0) {
            (best_cost, pos) = (c, tried);
        }
    }
    let mut order = vec![0; n];
    for (g, &s) in pos.iter().enumerate() {
        order[s] = g;
    }
    order
}

/// Slots of the groups (`pos[group] = slot`) strung along the loop: from the
/// group with the largest net outflow, always on to the unplaced group it
/// sends the most lots to (else the one with the most flow in all), each in
/// the next slot along the loop from slot 0.
fn greedy(f: &[Vec<f64>], d: &[Vec<f64>]) -> Vec<usize> {
    let n = f.len();
    let total = |g: usize| (0..n).map(|k| f[g][k] + f[k][g]).sum::<f64>();
    let net = |g: usize| (0..n).map(|k| f[g][k] - f[k][g]).sum::<f64>();
    let mut along: Vec<usize> = (0..n).collect();
    along.sort_by(|&a, &b| d[0][a].total_cmp(&d[0][b]));
    let mut placed = vec![false; n];
    let mut pos = vec![0; n];
    let first = (0..n).max_by(|&a, &b| net(a).total_cmp(&net(b)).then(b.cmp(&a))).unwrap_or(0);
    let mut cur = first;
    for &slot in &along {
        pos[cur] = slot;
        placed[cur] = true;
        let next = (0..n)
            .filter(|&g| !placed[g])
            .max_by(|&a, &b| f[cur][a].total_cmp(&f[cur][b]).then(total(a).total_cmp(&total(b))).then(b.cmp(&a)));
        match next {
            Some(g) => cur = g,
            None => break,
        }
    }
    pos
}

/// The part of the cost that involves group `a` or `b`.
fn part(pos: &[usize], a: usize, b: usize, f: &[Vec<f64>], d: &[Vec<f64>]) -> f64 {
    let mut c = 0.0;
    for k in 0..pos.len() {
        c += f[a][k] * d[pos[a]][pos[k]] + f[k][a] * d[pos[k]][pos[a]];
        if k != a {
            c += f[b][k] * d[pos[b]][pos[k]] + f[k][b] * d[pos[k]][pos[b]];
        }
    }
    c
}

/// Simulated annealing on group swaps from `pos`: a swap that lengthens the
/// cost by `delta` is taken with probability `exp(-delta / T)`; `T` starts at
/// the mean lengthening of random swaps and cools geometrically to
/// [`ANNEAL_COOLING_TO`] of it. Returns the best seen. Random stream:
/// `PyRandom::new(run)`.
fn anneal(mut pos: Vec<usize>, f: &[Vec<f64>], d: &[Vec<f64>], run: u64) -> Vec<usize> {
    let n = pos.len();
    if n < 2 {
        return pos;
    }
    let mut rng = PyRandom::new(run);
    let pick = |rng: &mut PyRandom| {
        let a = (rng.random() * n as f64) as usize % n;
        let b = (a + 1 + (rng.random() * (n - 1) as f64) as usize % (n - 1)) % n;
        (a, b)
    };
    let delta = |pos: &mut Vec<usize>, a: usize, b: usize| {
        let before = part(pos, a, b, f, d);
        pos.swap(a, b);
        let after = part(pos, a, b, f, d);
        pos.swap(a, b);
        after - before
    };
    let (mut up, mut ups) = (0.0, 0usize);
    for _ in 0..20 * n {
        let (a, b) = pick(&mut rng);
        let dc = delta(&mut pos, a, b);
        if dc > 0.0 {
            up += dc;
            ups += 1;
        }
    }
    if ups == 0 {
        return pos;
    }
    let moves = ANNEAL_MOVES_PER_GROUP * n;
    let t0 = up / ups as f64;
    let cool = wafertwin_numeric::math::pow(ANNEAL_COOLING_TO, 1.0 / moves as f64);
    let (mut t, mut now, mut best_gain, mut best) = (t0, 0.0, 0.0, pos.clone());
    for _ in 0..moves {
        let (a, b) = pick(&mut rng);
        let dc = delta(&mut pos, a, b);
        if dc <= 0.0 || rng.random() < wafertwin_numeric::math::exp(-dc / t) {
            pos.swap(a, b);
            now += dc;
            if now < best_gain {
                (best_gain, best) = (now, pos.clone());
            }
        }
        t *= cool;
    }
    best
}

/// Pairwise swaps from `pos` while one shortens the cost, first improvement first.
fn swaps(mut pos: Vec<usize>, f: &[Vec<f64>], d: &[Vec<f64>]) -> Vec<usize> {
    let n = pos.len();
    let part = |pos: &[usize], a: usize, b: usize| part(pos, a, b, f, d);
    for _ in 0..MAX_PASSES {
        let mut improved = false;
        for a in 0..n {
            for b in a + 1..n {
                let before = part(&pos, a, b);
                pos.swap(a, b);
                if part(&pos, a, b) < before - 1e-9 * before.abs().max(1.0) {
                    improved = true;
                } else {
                    pos.swap(a, b);
                }
            }
        }
        if !improved {
            break;
        }
    }
    pos
}

/// Lot-metres a month: each flow (group to group, lots a month) times the
/// shortest distance on `build_loop(layout)` between the groups' bay ports.
/// Groups without a bay in the layout are left out.
pub fn flow_distance_m(layout: &Layout, flows: &[(String, String, f64)]) -> f64 {
    let graph = build_loop(layout, 1.0, 1);
    let bay_of: HashMap<&str, &str> =
        layout.placements.iter().map(|p| (p.tool_group.as_str(), p.bay.as_str())).collect();
    let mut cache: HashMap<(&str, &str), f64> = HashMap::new();
    let mut total = 0.0;
    for (a, b, lots) in flows {
        let (Some(&ba), Some(&bb)) = (bay_of.get(a.as_str()), bay_of.get(b.as_str())) else { continue };
        if ba == bb {
            continue;
        }
        let m = *cache
            .entry((ba, bb))
            .or_insert_with(|| shortest_path_m(&graph, &format!("port-{ba}"), &format!("port-{bb}")));
        total += lots * m;
    }
    total
}
