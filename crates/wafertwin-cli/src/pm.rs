//! Searching PM intervals by simulation ([`tune_pm`]).

use std::collections::BTreeMap;
use std::path::Path;

use wafertwin_core::{EquipmentType, Scenario};

use super::{BoxError, Options, Run, Setup, ci95_of, mean_of, run_once, setup};

/// What [`tune_pm`] searches, and how.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct PmTuning {
    /// Equipment types to tune (empty: every type in the line with a PM
    /// plan by time or wafers).
    pub types: Vec<String>,
    /// Factors tried on a type's PM intervals (`every_h`, `every_wafers`);
    /// 0 drops those plans. Plans due on drift are kept as they are.
    pub factors: Vec<f64>,
    /// Share of the lots shipped with the given PMs a change may lose.
    pub max_loss: f64,
    /// Seeds per trial (`Options::seed` and the next ones; the same in
    /// every trial): figures are means over them.
    pub seeds: u32,
    /// Least relative cut of the mean cycle time a change must bring to be kept.
    pub min_gain: f64,
    /// Rounds over the types (a round without a kept change ends the search).
    pub passes: u32,
    /// Seeds after the search's ones on which the PMs as given and the best
    /// are run again (0: none): the search keeps the least of many noisy
    /// means, so its own figures flatter the best.
    pub confirm_seeds: u32,
}

impl Default for PmTuning {
    fn default() -> Self {
        Self {
            types: Vec::new(),
            factors: vec![0.0, 0.5, 0.75, 1.5, 2.0, 3.0],
            max_loss: 0.01,
            seeds: 1,
            min_gain: 0.0,
            passes: 1,
            confirm_seeds: 0,
        }
    }
}

impl PmTuning {
    /// Returns the value after `f` changed it (the type is `#[non_exhaustive]`).
    #[must_use]
    pub fn with(mut self, f: impl FnOnce(&mut Self)) -> Self {
        f(&mut self);
        self
    }
}

/// One set of PM intervals tried by [`tune_pm`]: its runs and their means.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct PmTrial {
    /// The factor on each tuned type's PM intervals (1: as given; 0: dropped).
    pub factors: BTreeMap<String, f64>,
    /// The type and factor this trial changed from the best so far (`None`: the PMs as given).
    pub changed: Option<(String, f64)>,
    /// Lots shipped (mean over the seeds, rounded).
    pub shipped: usize,
    /// Mean cycle time, hours (mean over the seeds).
    pub cycle_time_h: Option<f64>,
    /// Whether it ships enough: its mean at least `1 - max_loss` of the PMs as given.
    pub feasible: bool,
    /// The runs, by seed.
    pub runs: Vec<Run>,
}

impl PmTrial {
    /// Half-width of the 95 % confidence interval of the mean of `figure`
    /// over the runs (Student's t); `None` with fewer than two values.
    pub fn ci95(&self, figure: impl Fn(&Run) -> Option<f64>) -> Option<f64> {
        ci95_of(&self.runs, figure)
    }
}

/// What [`tune_pm`] found.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct PmTuned {
    /// Every set of intervals tried, the PMs as given first.
    pub trials: Vec<PmTrial>,
    /// The kept one: the shortest mean cycle time that ships enough.
    pub best: PmTrial,
    /// The tuned types with the best intervals.
    pub equipment: BTreeMap<String, EquipmentType>,
    /// With `confirm_seeds`: the PMs as given and the best on those seeds
    /// (the best is feasible against the first).
    pub confirmed: Option<(PmTrial, PmTrial)>,
}

/// `eq` with its PM intervals by time or wafers times `factor` (0: those
/// plans dropped); `None` when a plan would no longer outlast its duration.
pub fn scale_pm(eq: &EquipmentType, factor: f64) -> Option<EquipmentType> {
    let mut out = eq.clone();
    let mut plans = Vec::with_capacity(eq.pm.len());
    for m in &eq.pm {
        if m.every_h.is_none() && m.every_wafers.is_none() {
            plans.push(m.clone()); // due on drift
            continue;
        }
        if factor == 0.0 {
            continue;
        }
        let mut m = m.clone();
        if let Some(h) = m.every_h {
            let every = h * factor;
            if m.duration_h + m.duration_offset_h >= every {
                return None;
            }
            m.every_h = Some(every);
        }
        if let Some(w) = m.every_wafers {
            m.every_wafers = Some(((f64::from(w) * factor).round() as u32).max(1));
        }
        plans.push(m);
    }
    out.pm = plans;
    Some(out)
}

/// Whether `eq` has a PM plan by time or wafers.
fn tunable(eq: &EquipmentType) -> bool {
    eq.pm.iter().any(|m| m.every_h.is_some() || m.every_wafers.is_some())
}

/// Searches each equipment type's PM intervals for the shortest mean cycle
/// time that still ships at least `1 - max_loss` of the lots the line
/// ships with the PMs as given, by simulation only.
///
/// Coordinate search: the types are visited by their PM hours in the line
/// (tools x plan durations, most first); for each, every factor is tried
/// with the other types at their best so far, and the factor of the
/// shortest feasible cycle time is kept if it cuts the best by more than
/// `min_gain`. The tool counts stay as planned. `progress` sees each trial
/// as it ends.
pub fn tune_pm(
    spec: &Path,
    opts: &Options,
    tuning: &PmTuning,
    progress: &mut dyn FnMut(&PmTrial),
) -> Result<PmTuned, BoxError> {
    let PmTuning { types, factors, max_loss, seeds, min_gain, passes, confirm_seeds } = tuning;
    if !(0.0..1.0).contains(max_loss) {
        return Err(format!("max loss {max_loss} not in [0, 1)").into());
    }
    if *seeds == 0 {
        return Err("tuning needs at least one seed".into());
    }
    if factors.is_empty() || factors.iter().any(|f| !f.is_finite() || *f < 0.0) {
        return Err("factors must be finite and at least 0".into());
    }
    if min_gain.is_nan() || *min_gain < 0.0 {
        return Err(format!("min gain {min_gain} below 0").into());
    }
    let s = setup(spec, opts)?;
    let tool_group: BTreeMap<String, String> =
        s.line.placements.iter().map(|p| (p.tool_id.clone(), p.tool_group.clone())).collect();
    // tools of each type in the line
    let eq_of: BTreeMap<&str, &str> = s.groups.iter().map(|g| (g.id.as_str(), g.equipment_type.as_str())).collect();
    let mut tools: BTreeMap<&str, usize> = BTreeMap::new();
    for p in &s.line.placements {
        if let Some(e) = eq_of.get(p.tool_group.as_str()) {
            *tools.entry(e).or_default() += 1;
        }
    }
    let mut order: Vec<(String, f64)> = Vec::new();
    for (id, n) in &tools {
        let Some(eq) = s.fab.equipment.get(*id) else { continue };
        if !tunable(eq) || !(types.is_empty() || types.iter().any(|t| t == id)) {
            continue;
        }
        let hours: f64 = eq.pm.iter().filter(|m| m.at_drift.is_none()).map(|m| m.duration_h).sum();
        order.push((id.to_string(), hours * *n as f64));
    }
    if let Some(t) = types.iter().find(|t| !order.iter().any(|o| &o.0 == *t)) {
        return Err(format!("{t}: not an equipment type in the line with a PM plan by time or wafers").into());
    }
    order.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get());
    let mut current: BTreeMap<String, f64> = order.iter().map(|o| (o.0.clone(), 1.0)).collect();
    let mut trials: Vec<PmTrial> = Vec::new();
    let mut target = 0.0;
    // the trial of `factors` on seeds `from` .. `from + n` (None: a plan no longer fits)
    let evaluate = |factors: &BTreeMap<String, f64>,
                    changed: Option<(String, f64)>,
                    from: u64,
                    n: u32,
                    target: f64|
     -> Result<Option<PmTrial>, BoxError> {
        let mut equipment = s.fab.equipment.clone();
        for (id, &f) in factors {
            match scale_pm(&s.fab.equipment[id], f) {
                Some(eq) => equipment.insert(id.clone(), eq),
                None => return Ok(None),
            };
        }
        let scenarios: Vec<Scenario> = (0..u64::from(n))
            .map(|k| {
                let mut sc = s.scenario.clone();
                sc.seed = from + k;
                sc
            })
            .collect();
        let runs = runs_of(&s, &scenarios, &equipment, &tool_group, threads)?;
        let shipped = runs.iter().map(|r| r.shipped as f64).sum::<f64>() / runs.len() as f64;
        Ok(Some(PmTrial {
            factors: factors.clone(),
            changed,
            shipped: shipped.round() as usize,
            cycle_time_h: mean_of(runs.iter().map(|r| r.cycle_time_h)),
            feasible: shipped >= (1.0 - max_loss) * target,
            runs,
        }))
    };
    let shipped_of = |t: &PmTrial| t.runs.iter().map(|r| r.shipped as f64).sum::<f64>() / t.runs.len() as f64;
    let mut simulate = |factors: &BTreeMap<String, f64>,
                        changed: Option<(String, f64)>,
                        trials: &mut Vec<PmTrial>|
     -> Result<Option<PmTrial>, BoxError> {
        let given = changed.is_none();
        let Some(mut trial) = evaluate(factors, changed, opts.seed, *seeds, target)? else { return Ok(None) };
        if given {
            target = shipped_of(&trial);
            trial.feasible = true;
        }
        progress(&trial);
        trials.push(trial.clone());
        Ok(Some(trial))
    };
    let mut best = simulate(&current, None, &mut trials)?.ok_or("the PMs as given do not fit")?;
    let ct = |t: &PmTrial| t.cycle_time_h.unwrap_or(f64::INFINITY);
    for _ in 0..*passes {
        let mut kept = false;
        for (id, _) in &order {
            let mut pick: Option<PmTrial> = None;
            for &f in factors {
                if f == current[id] {
                    continue;
                }
                let mut tried = current.clone();
                tried.insert(id.clone(), f);
                let Some(t) = simulate(&tried, Some((id.clone(), f)), &mut trials)? else { continue };
                if t.feasible && ct(&t) < ct(&best) * (1.0 - min_gain) && pick.as_ref().is_none_or(|p| ct(&t) < ct(p)) {
                    pick = Some(t);
                }
            }
            if let Some(p) = pick {
                current.clone_from(&p.factors);
                best = p;
                kept = true;
            }
        }
        if !kept {
            break;
        }
    }
    let equipment =
        current.iter().map(|(id, &f)| (id.clone(), scale_pm(&s.fab.equipment[id], f).expect("tried before"))).collect();
    let confirmed = if *confirm_seeds > 0 {
        let from = opts.seed + u64::from(*seeds);
        let ones = current.keys().map(|id| (id.clone(), 1.0)).collect();
        let mut given = evaluate(&ones, None, from, *confirm_seeds, 0.0)?.expect("fits");
        given.feasible = true;
        let mut again = evaluate(&best.factors, best.changed.clone(), from, *confirm_seeds, shipped_of(&given))?
            .expect("tried before");
        again.feasible = shipped_of(&again) >= (1.0 - max_loss) * shipped_of(&given);
        Some((given, again))
    } else {
        None
    };
    Ok(PmTuned { trials, best, equipment, confirmed })
}

/// The runs of `scenarios` with `equipment`, in parallel chunks of `threads`.
fn runs_of(
    s: &Setup,
    scenarios: &[Scenario],
    equipment: &BTreeMap<String, EquipmentType>,
    tool_group: &BTreeMap<String, String>,
    threads: usize,
) -> Result<Vec<Run>, BoxError> {
    let mut done = Vec::new();
    for chunk in scenarios.chunks(threads) {
        let results: Vec<Result<(Run, i64), BoxError>> = std::thread::scope(|scope| {
            let handles: Vec<_> =
                chunk.iter().map(|sc| scope.spawn(|| run_once(s, sc, equipment, tool_group))).collect();
            handles.into_iter().map(|h| h.join().unwrap_or_else(|_| Err("a run panicked".into()))).collect()
        });
        for r in results {
            done.push(r?.0);
        }
    }
    Ok(done)
}
