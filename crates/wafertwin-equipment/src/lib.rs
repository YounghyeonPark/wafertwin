//! wafertwin-equipment (M3): equipment catalog and reliability sampling.
//!
//! Random draws match the Python reference exactly: [`tool_rng`] seeds a
//! [`PyRandom`] the way `wafertwin.equipment.tool_rng` seeds `random.Random`.

use std::collections::HashMap;

use wafertwin_core::{EquipmentType, FailureDist, RepairDist};
pub use wafertwin_numeric::PyRandom;
use wafertwin_numeric::{crc32, gamma, math};

/// Equipment types by id, in insertion order.
#[derive(Debug, Clone, Default)]
pub struct Catalog {
    items: Vec<EquipmentType>,
    index: HashMap<String, usize>,
}

impl Catalog {
    /// A catalog of `items`; a later item replaces an earlier one with the same id.
    pub fn new(items: impl IntoIterator<Item = EquipmentType>) -> Self {
        let mut c = Self::default();
        items.into_iter().for_each(|e| c.add(e));
        c
    }

    /// Adds `item`, replacing any type with the same id in place.
    pub fn add(&mut self, item: EquipmentType) {
        match self.index.get(&item.id) {
            Some(&i) => self.items[i] = item,
            None => {
                self.index.insert(item.id.clone(), self.items.len());
                self.items.push(item);
            }
        }
    }

    /// The type with this id.
    pub fn get(&self, id: &str) -> Option<&EquipmentType> {
        self.index.get(id).map(|&i| &self.items[i])
    }

    /// Whether a type with this id exists.
    pub fn contains(&self, id: &str) -> bool {
        self.index.contains_key(id)
    }

    /// All types, in insertion order.
    pub fn iter(&self) -> impl Iterator<Item = &EquipmentType> {
        self.items.iter()
    }

    /// Number of types.
    pub fn len(&self) -> usize {
        self.items.len()
    }

    /// Whether the catalog is empty.
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
}

/// Mean repair time in hours over all failures: `mttr_h`, with
/// `major_failure` weighted by the share of major ones. With `from_age_h`
/// that share is the one of a tool renewed by repairs alone (PMs that restore
/// it lower it). `None` without an MTTR.
pub fn mean_ttr_h(eq: &EquipmentType) -> Option<f64> {
    let mttr = eq.mttr_h?;
    let Some(m) = &eq.major_failure else { return Some(mttr) };
    let reach = match (m.from_age_h, eq.mtbf_h) {
        (age, Some(mtbf)) if age > 0.0 => {
            let k = if eq.failure_dist == FailureDist::Weibull { eq.weibull_shape } else { 1.0 };
            math::exp(-math::pow(age * gamma(1.0 + 1.0 / k) / mtbf, k))
        }
        _ => 1.0,
    };
    Some(mttr + m.probability * reach * (m.mttr_h - mttr))
}

/// Steady-state availability MTBF / (MTBF + mean repair time); 1.0 when either is unknown.
pub fn availability(eq: &EquipmentType) -> f64 {
    match (eq.mtbf_h, mean_ttr_h(eq)) {
        (Some(mtbf), Some(mttr)) if mtbf != 0.0 && mttr != 0.0 => mtbf / (mtbf + mttr),
        _ => 1.0,
    }
}

/// Whether breakdowns can be simulated for this type (MTBF and MTTR known).
pub fn can_fail(eq: Option<&EquipmentType>) -> bool {
    eq.is_some_and(|e| matches!((e.mtbf_h, e.mttr_h), (Some(a), Some(b)) if a != 0.0 && b != 0.0))
}

/// A reproducible random stream per tool and purpose, the same as Python's.
pub fn tool_rng(seed: u64, tool_id: &str, stream: &str) -> PyRandom {
    PyRandom::new(u64::from(crc32(format!("{seed}:{tool_id}:{stream}").as_bytes())))
}

/// Time to the next failure in hours, with mean `mtbf_h`. `None` without an MTBF.
pub fn sample_ttf_h(eq: &EquipmentType, rng: &mut PyRandom) -> Option<f64> {
    let mtbf = eq.mtbf_h?;
    Some(match eq.failure_dist {
        FailureDist::Weibull => {
            let k = eq.weibull_shape;
            let scale = mtbf / gamma(1.0 + 1.0 / k);
            rng.weibullvariate(scale, k)
        }
        FailureDist::Exponential => rng.expovariate(1.0 / mtbf),
    })
}

/// Time to the next failure in hours of a tool whose virtual age is `age_h`
/// (imperfect maintenance, Kijima type I): drawn from the failure
/// distribution conditioned on surviving to that age. At age 0, and for
/// exponential failures (no memory), it is [`sample_ttf_h`]. `None` without
/// an MTBF.
pub fn sample_residual_ttf_h(eq: &EquipmentType, rng: &mut PyRandom, age_h: f64) -> Option<f64> {
    if age_h <= 0.0 || eq.failure_dist == FailureDist::Exponential {
        return sample_ttf_h(eq, rng);
    }
    let mtbf = eq.mtbf_h?;
    let k = eq.weibull_shape;
    let scale = mtbf / gamma(1.0 + 1.0 / k);
    // inverse of S(age + t) / S(age) = u, the uniform drawn as weibullvariate does
    let u = 1.0 - rng.random();
    let total = scale * math::pow(math::pow(age_h / scale, k) - math::ln(u), 1.0 / k);
    Some((total - age_h).max(0.0))
}

/// Repair time in hours, with mean `mttr_h`. `None` without an MTTR.
pub fn sample_ttr_h(eq: &EquipmentType, rng: &mut PyRandom) -> Option<f64> {
    Some(repair_h(eq, eq.mttr_h?, rng))
}

/// Repair time in hours after a major failure, with mean `major_failure.mttr_h`. `None` without one.
pub fn sample_major_ttr_h(eq: &EquipmentType, rng: &mut PyRandom) -> Option<f64> {
    Some(repair_h(eq, eq.major_failure.as_ref()?.mttr_h, rng))
}

/// A draw from the type's repair time distribution, scaled to mean `mttr`.
fn repair_h(eq: &EquipmentType, mttr: f64, rng: &mut PyRandom) -> f64 {
    if eq.repair_dist == RepairDist::Fixed || eq.repair_cv == 0.0 {
        return mttr;
    }
    match eq.repair_dist {
        RepairDist::Exponential => rng.expovariate(1.0 / mttr),
        _ => {
            // Python: sqrt(log(1 + cv**2)), log(mttr) - sigma**2 / 2; `**` is C pow().
            let sigma = math::ln(1.0 + math::pow(eq.repair_cv, 2.0)).sqrt();
            let mu = math::ln(mttr) - math::pow(sigma, 2.0) / 2.0;
            rng.lognormvariate(mu, sigma)
        }
    }
}
