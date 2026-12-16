//! wafertwin-capacity (M4): static capacity model -> tool counts per group.

use std::collections::{BTreeMap, HashMap};

use wafertwin_core::{EquipmentType, ProductSpec, Recipe, Route, ToolGroup};
use wafertwin_equipment::availability;
use wafertwin_numeric::py_round;

/// Minutes in the 30-day planning month.
pub const MINUTES_PER_MONTH: u32 = 30 * 24 * 60;

/// Planned utilisation the Python reference uses when none is given.
pub const DEFAULT_TARGET_UTILIZATION: f64 = 0.85;

/// Why a plan cannot be made.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum CapacityError {
    /// Target outside (0, 1].
    #[error("target_utilization must be in (0, 1], got {0}")]
    Target(f64),
    /// A product names a route that is not given.
    #[error("product {product:?} uses unknown route {route:?}")]
    UnknownRoute {
        /// The product.
        product: String,
        /// The missing route.
        route: String,
    },
}

/// Share of calendar time left by time-based and drift-based PM plans (1.0
/// without any; a drift-based plan as if no failure or other PM renewed the
/// tool before it).
pub fn pm_uptime(eq: &EquipmentType) -> f64 {
    let every_h = |m: &wafertwin_core::Maintenance| {
        m.every_h.or_else(|| Some(eq.drift.as_ref()?.days_to(m.at_drift?) * 24.0 + m.duration_h))
    };
    let lost: f64 = eq.pm.iter().filter_map(|m| every_h(m).map(|every| m.duration_h / every)).sum();
    (1.0 - lost).max(f64::MIN_POSITIVE)
}

/// Minutes per tool group and month that counter-based PM plans take, for
/// `wafers` processed per month.
fn pm_load_min(eq: &EquipmentType, wafers: f64) -> f64 {
    eq.pm.iter().filter_map(|m| m.every_wafers.map(|n| wafers / f64::from(n) * m.duration_h * 60.0)).sum()
}

/// Relative difference between a step's `process_time_min` and its timed
/// recipe's time above which `recipe_time_issues` reports the step.
pub const RECIPE_TIME_TOLERANCE: f64 = 0.1;

/// Steps whose planned `process_time_min` (used here, for due dates and by
/// dispatchers) differs by more than `RECIPE_TIME_TOLERANCE` from the time
/// their timed recipe gives a full batch (`batch_size_lots` lots of the
/// product's `lot_size` wafers), the time the simulator runs.
///
/// One issue per step and batch size in wafers, in product then route order;
/// products with an unknown route and unknown recipes are skipped.
pub fn recipe_time_issues(
    products: &[ProductSpec],
    routes: &BTreeMap<String, Route>,
    recipes: &BTreeMap<String, Recipe>,
) -> Vec<String> {
    let mut seen: Vec<(&str, u32)> = Vec::new();
    let mut issues = Vec::new();
    for p in products {
        let Some(route) = routes.get(&p.route_id) else { continue };
        for s in &route.steps {
            let Some(r) = s.recipe_id.as_deref().and_then(|id| recipes.get(id)) else { continue };
            let wafers = p.lot_size * s.batch_size_lots;
            let Some(job) = r.job_min(wafers) else { continue };
            if seen.contains(&(s.id.as_str(), wafers)) {
                continue;
            }
            seen.push((&s.id, wafers));
            if (s.process_time_min - job).abs() > RECIPE_TIME_TOLERANCE * job {
                issues.push(format!(
                    "step {}: process_time_min {} but recipe {} takes {} min for {} wafers ({} lots of {})",
                    s.id,
                    s.process_time_min,
                    r.id,
                    py_round(job, 2),
                    wafers,
                    s.batch_size_lots,
                    p.id
                ));
            }
        }
    }
    issues
}

/// Lot moves per month between tool groups: for each pair of consecutive
/// steps of a route on different groups, the lots a month that make the move
/// (rework loops counted by their visits; sampled steps as if always run).
/// Pairs in order of first occurrence, summed over products.
pub fn group_flows(
    products: &[ProductSpec],
    routes: &BTreeMap<String, Route>,
) -> Result<Vec<(String, String, f64)>, CapacityError> {
    let mut flows: Vec<(String, String, f64)> = Vec::new();
    for p in products {
        let route = routes
            .get(&p.route_id)
            .ok_or_else(|| CapacityError::UnknownRoute { product: p.id.clone(), route: p.route_id.clone() })?;
        let lots_per_month = p.wafer_starts_per_month / f64::from(p.lot_size);
        let visits = route.visits();
        for (k, w) in route.steps.windows(2).enumerate() {
            let (a, b) = (&w[0].tool_group, &w[1].tool_group);
            if a == b {
                continue;
            }
            let lots = lots_per_month * visits[k];
            match flows.iter_mut().find(|(x, y, _)| x == a && y == b) {
                Some((_, _, f)) => *f += lots,
                None => flows.push((a.clone(), b.clone(), lots)),
            }
        }
    }
    Ok(flows)
}

/// Tools needed so planned utilisation stays at or under `target_utilization`.
///
/// Groups come in order of first use across the products' routes; each group
/// gets the equipment type of the same id (availability 1.0 if unknown).
pub fn plan(
    products: &[ProductSpec],
    routes: &BTreeMap<String, Route>,
    equipment: &BTreeMap<String, EquipmentType>,
    target_utilization: f64,
) -> Result<Vec<ToolGroup>, CapacityError> {
    if !(target_utilization > 0.0 && target_utilization <= 1.0) {
        return Err(CapacityError::Target(target_utilization));
    }
    // Load per tool group in minutes per month, in order of first use, and
    // the wafers each group processes per month (for counter-based PM).
    let mut load_min: Vec<(&str, f64)> = Vec::new();
    let mut wafers: HashMap<&str, f64> = HashMap::new();
    for p in products {
        let route = routes
            .get(&p.route_id)
            .ok_or_else(|| CapacityError::UnknownRoute { product: p.id.clone(), route: p.route_id.clone() })?;
        let lots_per_month = p.wafer_starts_per_month / f64::from(p.lot_size);
        // rework loops run their steps more than once per lot (1.0 without rework)
        for (s, v) in route.steps.iter().zip(route.visits()) {
            let lots = lots_per_month * v;
            *wafers.entry(&s.tool_group).or_insert(0.0) += p.wafer_starts_per_month * s.sampling_probability * v;
            let mut add = lots * s.expected_min() / f64::from(s.batch_size_lots);
            if s.setup_always {
                // a setup before every job; setups on change depend on the dispatching and are not planned
                add += lots * s.sampling_probability * s.setup_min / f64::from(s.batch_size_lots);
            }
            match load_min.iter_mut().find(|(g, _)| *g == s.tool_group) {
                Some((_, load)) => *load += add,
                None => load_min.push((&s.tool_group, 0.0 + add)),
            }
        }
    }

    let month = f64::from(MINUTES_PER_MONTH);
    Ok(load_min
        .into_iter()
        .map(|(tg, load)| {
            let eq = equipment.get(tg);
            let avail = eq.map_or(1.0, availability) * eq.map_or(1.0, pm_uptime);
            let load = load + eq.map_or(0.0, |e| pm_load_min(e, wafers[tg]));
            let capacity_per_tool = month * avail * target_utilization;
            let count = (load / capacity_per_tool).ceil().max(1.0) as u32;
            let util = load / (f64::from(count) * month * avail);
            {
                let mut v = ToolGroup::default();
                v.id = tg.to_owned();
                v.equipment_type = tg.to_owned();
                v.count = count;
                v.dispatch_rule = "fifo".into();
                v.utilization_planned = Some(py_round(util, 3));
                v
            }
        })
        .collect())
}
