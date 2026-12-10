//! wafertwin-capacity (M4): static capacity model -> tool counts per group.

use std::collections::BTreeMap;

use wafertwin_core::{EquipmentType, ProductSpec, Route, ToolGroup};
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
    // Load per tool group in minutes per month, in order of first use.
    let mut load_min: Vec<(&str, f64)> = Vec::new();
    for p in products {
        let route = routes
            .get(&p.route_id)
            .ok_or_else(|| CapacityError::UnknownRoute { product: p.id.clone(), route: p.route_id.clone() })?;
        let lots_per_month = p.wafer_starts_per_month / f64::from(p.lot_size);
        for s in &route.steps {
            let add = lots_per_month * s.process_time_min / f64::from(s.batch_size_lots);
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
            let avail = equipment.get(tg).map_or(1.0, availability);
            let capacity_per_tool = month * avail * target_utilization;
            let count = (load / capacity_per_tool).ceil().max(1.0) as u32;
            let util = load / (f64::from(count) * month * avail);
            ToolGroup {
                id: tg.to_owned(),
                equipment_type: tg.to_owned(),
                count,
                dispatch_rule: "fifo".into(),
                utilization_planned: Some(py_round(util, 3)),
            }
        })
        .collect())
}
