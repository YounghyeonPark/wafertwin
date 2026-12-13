//! Synthetic fabs of any size, for studies the mini fab is too small for
//! (vehicle contention, rail blocking, intrabay transport, layout solvers).
//!
//! [`generate`] builds a `fabspec-json` document from a handful of knobs:
//! nine process families (litho, etch, CVD, PVD, wet, furnace, implant, CMP,
//! metrology) split into `tool_types` tool groups, routes of `layers` mask
//! layers (front end: oxidation, litho, etch, implant; contacts: CVD, CMP,
//! litho, etch; metal: CVD, litho, etch, PVD, CMP), one route per product.
//! Each step goes to the family's least loaded tool group so far, so the
//! groups share the work evenly. Process times vary by +/- 20 % per step,
//! drawn from `seed`. The cleanroom is sized from the capacity plan at
//! `target_utilization`, with bays wide enough for two facing rows and an aisle.
//!
//! All numbers are illustrative, not from a real fab.

use std::collections::BTreeMap;

use serde_json::{Value, json};
use wafertwin_core::{CoreError, EquipmentType, ProductSpec, Route, from_value};
use wafertwin_numeric::{PyRandom, py_round};

/// Knobs of [`generate`].
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct Params {
    /// Tool groups in all (at least one per family, so at least 9).
    pub tool_types: usize,
    /// Mask layers per route.
    pub layers: u32,
    /// Products, one route each.
    pub products: u32,
    /// Wafer starts per month of all products together.
    pub wafer_starts_per_month: f64,
    /// Wafers per lot.
    pub lot_size: u32,
    /// Seed of the process-time draws.
    pub seed: u64,
    /// Planned utilization the cleanroom is sized for.
    pub target_utilization: f64,
    /// Rows of bays the cleanroom is sized for (the `bay-rows` solver; 1 for `bay-grid`).
    pub rows: u32,
}

impl Params {
    /// Returns the value after `f` changed it (the type is `#[non_exhaustive]`).
    #[must_use]
    pub fn with(mut self, f: impl FnOnce(&mut Self)) -> Self {
        f(&mut self);
        self
    }
}

impl Default for Params {
    fn default() -> Self {
        Self {
            tool_types: 30,
            layers: 20,
            products: 3,
            wafer_starts_per_month: 40_000.0,
            lot_size: 25,
            seed: 0,
            target_utilization: 0.85,
            rows: 1,
        }
    }
}

/// A process family: equipment and the time of one job.
struct Family {
    id: &'static str,
    name: &'static str,
    footprint_m: (f64, f64),
    height_m: f64,
    mtbf_h: f64,
    mttr_h: f64,
    template: &'static str,
    minutes: f64,
    batch: u32,
}

const FAMILIES: [Family; 9] = [
    fam("LITHO", "Scanner + track", (4.0, 5.0), 3.0, 200.0, 6.0, "litho", 35.0, 1),
    fam("ETCH", "Plasma etcher", (2.5, 3.5), 2.5, 150.0, 4.0, "etch", 45.0, 1),
    fam("CVD", "CVD chamber", (2.5, 3.5), 2.5, 300.0, 5.0, "cvd", 60.0, 1),
    fam("PVD", "PVD cluster", (3.0, 4.0), 2.5, 300.0, 5.0, "cvd", 50.0, 1),
    fam("WET", "Wet bench", (2.0, 5.0), 2.4, 400.0, 3.0, "wet", 30.0, 2),
    fam("FURNACE", "Vertical furnace", (2.5, 5.0), 4.0, 500.0, 8.0, "furnace", 240.0, 4),
    fam("IMPLANT", "Ion implanter", (3.0, 5.0), 2.8, 250.0, 10.0, "implant", 40.0, 1),
    fam("CMP", "CMP polisher", (3.0, 4.0), 2.5, 180.0, 4.0, "cmp", 50.0, 1),
    fam("METRO", "Metrology", (1.5, 2.0), 2.0, 800.0, 2.0, "metrology", 20.0, 1),
];

#[allow(clippy::too_many_arguments)]
const fn fam(
    id: &'static str,
    name: &'static str,
    footprint_m: (f64, f64),
    height_m: f64,
    mtbf_h: f64,
    mttr_h: f64,
    template: &'static str,
    minutes: f64,
    batch: u32,
) -> Family {
    Family { id, name, footprint_m, height_m, mtbf_h, mttr_h, template, minutes, batch }
}

/// Steps of layer `i` of `n`, as family indices into [`FAMILIES`].
fn layer(i: u32, n: u32) -> &'static [usize] {
    const FRONT: [usize; 8] = [4, 5, 0, 1, 4, 6, 4, 8]; // wet, furnace, litho, etch, wet, implant, wet, metro
    const CONTACT: [usize; 7] = [2, 7, 0, 1, 4, 3, 8]; // cvd, cmp, litho, etch, wet, pvd, metro
    const METAL: [usize; 7] = [2, 0, 1, 4, 3, 7, 8]; // cvd, litho, etch, wet, pvd, cmp, metro
    if 3 * i < n {
        &FRONT
    } else if 2 * i < n {
        &CONTACT
    } else {
        &METAL
    }
}

/// Tool groups per family: `total` split by each family's share of the work.
fn split(total: usize, layers: u32) -> Vec<usize> {
    let mut work = [0.0; 9];
    for i in 0..layers {
        for &f in layer(i, layers) {
            work[f] += FAMILIES[f].minutes / f64::from(FAMILIES[f].batch);
        }
    }
    let visits = |f: usize| (0..layers).map(|i| layer(i, layers).iter().filter(|&&g| g == f).count()).sum::<usize>();
    let sum: f64 = work.iter().sum();
    let mut n: Vec<usize> = (0..9)
        .map(|f| if visits(f) == 0 { 0 } else { ((total as f64 * work[f] / sum).floor() as usize).clamp(1, visits(f)) })
        .collect();
    // hand out the rest by the largest work per group
    while n.iter().sum::<usize>() < total {
        let best = (0..9)
            .filter(|&f| n[f] < visits(f))
            .max_by(|&a, &b| (work[a] / n[a] as f64).total_cmp(&(work[b] / n[b] as f64)));
        match best {
            Some(f) => n[f] += 1,
            None => break, // more groups than steps
        }
    }
    n
}

fn group_id(f: usize, k: usize, n: usize) -> String {
    if n == 1 { FAMILIES[f].id.to_owned() } else { format!("{}-{}", FAMILIES[f].id, k + 1) }
}

/// A synthetic fab spec, and its tool groups from the capacity plan the
/// cleanroom is sized for.
pub fn generate(p: &Params) -> Result<Value, CoreError> {
    let bad = |m: &str| Err(CoreError::Plugin(format!("synthetic fab: {m}")));
    if p.tool_types < FAMILIES.len() {
        return bad(&format!("tool_types must be at least {}", FAMILIES.len()));
    }
    if p.layers == 0 || p.products == 0 || p.lot_size == 0 || p.rows == 0 {
        return bad("layers, products, lot_size and rows must be positive");
    }
    if p.wafer_starts_per_month.is_nan() || p.wafer_starts_per_month <= 0.0 {
        return bad("wafer_starts_per_month must be positive");
    }
    let groups = split(p.tool_types, p.layers);
    let mut rng = PyRandom::new(p.seed);
    let mut load: Vec<Vec<f64>> = groups.iter().map(|&n| vec![0.0; n]).collect();

    let mut routes = Vec::new();
    let mut products = Vec::new();
    let starts = py_round(p.wafer_starts_per_month / f64::from(p.products), 1);
    for k in 1..=p.products {
        let (pid, rid) = (format!("P{k}"), format!("R{k}"));
        let mut steps = Vec::new();
        for i in 0..p.layers {
            for &f in layer(i, p.layers) {
                let fam = &FAMILIES[f];
                let minutes = py_round(fam.minutes * (0.8 + 0.4 * rng.random()), 1);
                // the family's least loaded group so far (first on ties)
                let g = (0..groups[f]).min_by(|&a, &b| load[f][a].total_cmp(&load[f][b])).unwrap_or(0);
                load[f][g] += minutes / f64::from(fam.batch);
                let mut step = json!({
                    "id": format!("{pid}-S{:03}", steps.len() + 1),
                    "name": format!("Layer {} {}", i + 1, fam.id.to_lowercase()),
                    "tool_group": group_id(f, g, groups[f]),
                    "process_time_min": minutes,
                });
                if fam.batch > 1 {
                    step["batch_size_lots"] = json!(fam.batch);
                }
                steps.push(step);
            }
        }
        routes.push(json!({"id": rid, "steps": steps}));
        products.push(json!({
            "id": pid,
            "name": format!("Synthetic product {k}"),
            "route_id": rid,
            "wafer_starts_per_month": starts,
            "lot_size": p.lot_size,
        }));
    }

    let mut equipment = Vec::new();
    for (f, fam) in FAMILIES.iter().enumerate() {
        for k in 0..groups[f] {
            equipment.push(json!({
                "id": group_id(f, k, groups[f]),
                "name": fam.name,
                "footprint_m": [fam.footprint_m.0, fam.footprint_m.1],
                "height_m": fam.height_m,
                "mtbf_h": fam.mtbf_h,
                "mttr_h": fam.mttr_h,
                "sensor_template": fam.template,
            }));
        }
    }

    // size the cleanroom for the capacity plan: two facing rows per bay plus an aisle
    let typed_products =
        products.iter().map(|v| from_value::<ProductSpec>(v.clone())).collect::<Result<Vec<_>, _>>()?;
    let mut routes_by_id = BTreeMap::new();
    for v in &routes {
        let r: Route = from_value(v.clone())?;
        routes_by_id.insert(r.id.clone(), r);
    }
    let mut eq_by_id = BTreeMap::new();
    for v in &equipment {
        let e: EquipmentType = from_value(v.clone())?;
        eq_by_id.insert(e.id.clone(), e);
    }
    let plan = wafertwin_capacity::plan(&typed_products, &routes_by_id, &eq_by_id, p.target_utilization)
        .map_err(|e| CoreError::Plugin(format!("synthetic fab: {e}")))?;
    let depth = FAMILIES.iter().map(|f| f.footprint_m.1).fold(0.0, f64::max);
    let (bay_width, aisle) = (2.0 * depth + 3.0, 3.0);
    let mut length: f64 = 0.0;
    for tg in &plan {
        let (w, _) = eq_by_id[&tg.equipment_type].footprint_m;
        length = length.max(f64::from(tg.count.div_ceil(2)) * (w + 1.0) + 1.0);
    }
    // rows as the bay-rows solver lays them: the same number of bays a row, 5 m between rows
    let rows = (p.rows as usize).min(plan.len().max(1));
    let per_row = plan.len().div_ceil(rows);
    let site = json!({
        "id": "synthetic-site",
        "cleanroom_width_m": (per_row as f64 * (bay_width + aisle) + 10.0).ceil(),
        "cleanroom_length_m": (rows as f64 * (length + 5.0) - 5.0 + 10.0).ceil(),
        "bay_width_m": bay_width,
        "aisle_width_m": aisle,
    });
    Ok(json!({"products": products, "site": site, "routes": routes, "equipment": equipment}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_split_by_work_and_add_up() {
        let n = split(30, 20);
        assert_eq!(n.iter().sum::<usize>(), 30);
        assert!(n.iter().all(|&k| k >= 1));
        // the furnace (4 h, batch of 4) gets more groups than metrology (20 min)
        assert!(n[5] >= n[8], "{n:?}");
        // never more groups than steps of a family
        assert_eq!(split(500, 1).iter().sum::<usize>(), 8, "one front-end layer has 8 steps in 6 families");
    }
}
