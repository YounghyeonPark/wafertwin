//! Searching PM intervals by simulation ([`tune_pm`]).

use std::collections::BTreeMap;
use std::path::Path;

use wafertwin_analytics::{
    FitOptions, PmAdvice, PmClock, PmGroup, PmPlan, PmPlanOptions, down_times, fit_failures_with, plan_pm,
};
use wafertwin_core::{EquipmentType, Scenario};

use super::{
    BoxError, Objective, Options, Run, Setup, check_targets, ci95_of, clear_of, mean_of, paired_difference, seed_gap,
    setup, shipped_mean,
};
use crate::joint_worth::RunCache;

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
    /// Least relative gain of the objective's mean (cycle time cut, lots
    /// shipped more) a change must bring to be kept.
    pub min_gain: f64,
    /// Rounds over the types (a round without a kept change ends the search).
    pub passes: u32,
    /// Seeds after the search's ones on which the PMs as given and the best
    /// are run again (0: none): the search keeps the least of many noisy
    /// means, so its own figures flatter the best.
    pub confirm_seeds: u32,
    /// Most seeds a trial may get (0 or at most `seeds`: always `seeds`,
    /// means compared). Above `seeds`, a change is kept only when the
    /// paired 95 % interval (same seeds) of its gain on the best so far
    /// lies above `min_gain` of the best's mean, and the paired
    /// mean of lots shipped is at least `-max_loss` of the PMs as given;
    /// while either interval holds its threshold, the trials get `seeds`
    /// more seeds, up to `max_seeds` (then a change not clearly better is
    /// dropped).
    pub max_seeds: u32,
    /// Lots a trial must ship on average, instead of `1 - max_loss` of the
    /// PMs as given (with `max_seeds`: the 95 % interval of its mean decides
    /// against it).
    pub target_shipped: Option<f64>,
    /// Lots each seed's run must ship, by seed from the options' seed
    /// (empty: none), as [`crate::Tuning::target_by_seed`]: a paired comparison
    /// with the runs they come from, before `target_shipped` (which the
    /// confirmation still uses).
    pub target_by_seed: Vec<f64>,
    /// Start from PM plans fitted to a run with the PMs as given (seed
    /// `Options::seed`): failures fitted per type at the restoration of its
    /// most frequent plan by time or wafers (`wafertwin_analytics::plan_pm`;
    /// wafers turned into hours at the rate the type's tools processed them
    /// in that run), the plan's interval over that plan's as the type's factor (0 for
    /// `no_gain` and `no_ageing`). The planned factors are tried first and
    /// kept as a change is; the search then tries `factors` times each
    /// type's start (a dropped PM: `factors` as given, 1 included).
    pub from_plan: bool,
    /// With `from_plan`: plan for the shortest wait of the work of each type's
    /// tool groups instead of one tool's availability
    /// ([`wafertwin_analytics::PmGroup`]): their mean number of tools, load and
    /// job hours in that run, the PMs together unless `Scenario.pm_stagger`.
    pub plan_group: bool,
    /// What the factors scale: PM intervals (default) or setup campaigns.
    pub knob: Knob,
    /// What a change is kept for: a shorter mean cycle time (default) or more
    /// lots shipped. Where failures scrap lots
    /// (`EquipmentType::scrap_on_failure`) the cycle time misleads: a
    /// scrapped lot is one fewer to wait for. [`Objective::ShippedFirst`]
    /// looks at both, on the paired 95 % intervals (also without
    /// `max_seeds`, on `seeds`): a change that clearly ships more (by
    /// `min_gain`) is kept, one that clearly ships fewer dropped, and one in
    /// between kept when its mean loses no lots and its cycle time is
    /// clearly shorter (by `min_gain`). [`Objective::Worth`] adds the two up
    /// in lots; `min_gain` is then a share of the lots shipped.
    pub objective: Objective,
    /// The longest PM interval allowed, as a factor (at least 1) on the
    /// spec's (`None`: no bound): a factor past it, and 0 (no PMs), is tried
    /// at it instead, also when [`crate::tune_joint`] scales a round's
    /// intervals again. For what the model does not know: a log shows
    /// nothing about tools older than the PMs let them get.
    pub max_stretch: Option<f64>,
}

/// [`Objective::ShippedFirst`]'s verdict on the paired differences (mean, 95 %
/// half-width) of lots shipped and cycle time: `None` while neither decides.
pub(crate) fn shipped_first(
    lots: (f64, Option<f64>),
    hours: Option<(f64, Option<f64>)>,
    least_lots: f64,
    cut: f64,
) -> Option<bool> {
    let (d, hw) = lots;
    if d > least_lots && clear_of(d, hw, least_lots) {
        return Some(true);
    }
    if d < 0.0 && clear_of(d, hw, 0.0) {
        return Some(false);
    }
    (d >= 0.0 && hours.is_some_and(|(h, hw)| h < cut && clear_of(h, hw, cut))).then_some(true)
}

/// The figure of a run `objective` wants small.
pub(crate) fn figure(objective: Objective, r: &Run) -> Option<f64> {
    match objective {
        Objective::Worth(lots) | Objective::WorthLead(lots) => objective.hours(r).map(|h| lots * h - r.shipped as f64),
        Objective::CycleTime | Objective::ShippedFirst => r.cycle_time_h,
        Objective::Shipped => Some(-(r.shipped as f64)),
    }
}

/// What [`tune_pm`]'s factors scale.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum Knob {
    /// The PM intervals by time or wafers ([`scale_pm`]).
    #[default]
    PmIntervals,
    /// The setup campaigns: `SetupChange::min_runs` of the changes with a
    /// campaign ([`scale_campaigns`]; 0 or a factor rounding below one run:
    /// no campaign). Types without one are not tuned.
    Campaigns,
}

impl Knob {
    /// Whether `eq` has something this knob scales.
    pub fn tunable(self, eq: &EquipmentType) -> bool {
        match self {
            Self::PmIntervals => tunable(eq),
            Self::Campaigns => eq.setup_changes.iter().any(|c| c.min_runs > 1),
        }
    }

    /// `eq` scaled by `factor` (`None`: it no longer fits).
    pub fn scale(self, eq: &EquipmentType, factor: f64) -> Option<EquipmentType> {
        match self {
            Self::PmIntervals => scale_pm(eq, factor),
            Self::Campaigns => Some(scale_campaigns(eq, factor)),
        }
    }

    /// Hours (PM) or minutes (setups) a tool of `eq` gives the knob, by
    /// which the search orders the types (times their tools).
    fn weight(self, eq: &EquipmentType) -> f64 {
        match self {
            Self::PmIntervals => eq.pm.iter().filter(|m| m.at_drift.is_none()).map(|m| m.duration_h).sum(),
            Self::Campaigns => eq.setup_changes.iter().filter(|c| c.min_runs > 1).map(|c| c.setup_min).sum(),
        }
    }

    fn what(self) -> &'static str {
        match self {
            Self::PmIntervals => "a PM plan by time or wafers",
            Self::Campaigns => "a setup campaign",
        }
    }
}

/// `eq` with the minimal runs of its setup campaigns (`min_runs` above 1)
/// times `factor`, rounded, at least 1 (no campaign).
pub fn scale_campaigns(eq: &EquipmentType, factor: f64) -> EquipmentType {
    let mut out = eq.clone();
    for c in &mut out.setup_changes {
        if c.min_runs > 1 {
            c.min_runs = ((f64::from(c.min_runs) * factor).round() as u32).max(1);
        }
    }
    out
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
            max_seeds: 0,
            target_shipped: None,
            target_by_seed: Vec::new(),
            from_plan: false,
            plan_group: false,
            knob: Knob::PmIntervals,
            objective: Objective::CycleTime,
            max_stretch: None,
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
    /// The type and factor this trial changed from the best so far (`None`:
    /// the PMs as given, or the plan's).
    pub changed: Option<(String, f64)>,
    /// The planned factors (`PmTuning::from_plan`).
    pub planned: bool,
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
    /// The kept one: the best by the objective that ships enough.
    pub best: PmTrial,
    /// The tuned types with the best intervals.
    pub equipment: BTreeMap<String, EquipmentType>,
    /// With `confirm_seeds`: the PMs as given and the best on those seeds
    /// (the best is feasible against the first).
    pub confirmed: Option<(PmTrial, PmTrial)>,
    /// With `from_plan`: each planned type's plan (types without a repair
    /// time, or counting wafers on tools that processed none, are not planned).
    pub plans: BTreeMap<String, PmPlan>,
    /// With `from_plan`: wafers per calendar hour a tool of each type
    /// processed in the planning run.
    pub wafers_per_h: BTreeMap<String, f64>,
}

/// `eq` with its PM intervals by time or wafers times `factor` (0: those
/// plans dropped), those of tools with plans of their own too; `None` when a
/// plan would no longer outlast its duration.
pub fn scale_pm(eq: &EquipmentType, factor: f64) -> Option<EquipmentType> {
    let mut fits = true;
    let out = eq.map_models(|e| {
        scale_model(e, factor).unwrap_or_else(|| {
            fits = false;
            e.clone()
        })
    });
    fits.then_some(out)
}

/// [`scale_pm`] on one model.
fn scale_model(eq: &EquipmentType, factor: f64) -> Option<EquipmentType> {
    let mut out = eq.clone();
    if factor == 0.0 {
        out.retain_pm(|m| m.every_h.is_none() && m.every_wafers.is_none());
        return Some(out);
    }
    for m in &mut out.pm {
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
    }
    Some(out)
}

/// The largest factor on `eq`'s PM intervals by time or wafers that keeps
/// each within `most` times that of the same plan in `given`; at least 1.
fn room(given: &EquipmentType, eq: &EquipmentType, most: f64) -> f64 {
    let own = given.tools.keys().chain(eq.tools.keys()).map(String::as_str);
    let of = |tool: &str| room_of(&given.of_tool(tool), &eq.of_tool(tool), most);
    std::iter::once("").chain(own).map(of).fold(f64::INFINITY, f64::min)
}

/// [`room`] on one model.
fn room_of(given: &EquipmentType, eq: &EquipmentType, most: f64) -> f64 {
    let every = |m: &wafertwin_core::Maintenance| m.every_h.or(m.every_wafers.map(f64::from));
    let left = eq
        .pm
        .iter()
        .filter_map(|m| {
            let first = given.pm.iter().find(|g| g.name == m.name)?;
            Some(most * every(first)? / every(m)?)
        })
        .fold(f64::INFINITY, f64::min);
    // at the bound but for the rounding of the products: no room
    if left < 1.0 + 1e-9 { 1.0 } else { left }
}

/// Whether `eq` or a tool with a model of its own has a PM plan by time or wafers.
pub(crate) fn tunable(eq: &EquipmentType) -> bool {
    let own = eq.tools.values().filter_map(|t| t.pm.as_ref()).flatten();
    eq.pm.iter().chain(own).any(|m| m.every_h.is_some() || m.every_wafers.is_some())
}

/// Searches each equipment type's PM intervals for the shortest mean cycle
/// time (or, with [`Objective::Shipped`], the most lots shipped) that still ships at least `1 - max_loss` of the lots the line
/// ships with the PMs as given, by simulation only.
///
/// Coordinate search: the types are visited by their PM hours in the line
/// (tools x plan durations, most first); for each, every factor is tried
/// with the other types at their best so far, and the factor of the
/// best feasible objective is kept if it betters the best so far by more
/// than `min_gain`. The tool counts stay as planned. `progress` sees each trial
/// as it ends. With [`Knob::Campaigns`] the factors scale the types' setup
/// campaigns instead (ordered by tools x setup minutes of the changes with
/// a campaign), the PMs staying as given.
pub fn tune_pm(
    spec: &Path,
    opts: &Options,
    tuning: &PmTuning,
    progress: &mut dyn FnMut(&PmTrial),
) -> Result<PmTuned, BoxError> {
    tune_pm_cached(spec, opts, tuning, None, &RunCache::default(), progress)
}

/// [`tune_pm`] that takes the runs `cache` holds and adds its own;
/// `max_stretch` counts from the PMs of `first` (`None`: the line's own).
pub(crate) fn tune_pm_cached(
    spec: &Path,
    opts: &Options,
    tuning: &PmTuning,
    first: Option<&BTreeMap<String, EquipmentType>>,
    cache: &RunCache,
    progress: &mut dyn FnMut(&PmTrial),
) -> Result<PmTuned, BoxError> {
    let PmTuning {
        types,
        factors,
        max_loss,
        seeds,
        min_gain,
        passes,
        confirm_seeds,
        max_seeds,
        target_shipped,
        target_by_seed,
        from_plan,
        plan_group,
        knob,
        objective,
        max_stretch,
    } = tuning;
    if *from_plan && *knob != Knob::PmIntervals {
        return Err("from_plan plans PM intervals only".into());
    }
    if *plan_group && !*from_plan {
        return Err("plan_group needs from_plan".into());
    }
    if let Some(x) = max_stretch {
        if !(x.is_finite() && *x >= 1.0) {
            return Err(format!("max stretch {x} not a factor of at least 1").into());
        }
        if *knob != Knob::PmIntervals {
            return Err("max stretch bounds PM intervals only".into());
        }
    }
    let by_seed = !target_by_seed.is_empty();
    if !(0.0..1.0).contains(max_loss) {
        return Err(format!("max loss {max_loss} not in [0, 1)").into());
    }
    if *seeds == 0 {
        return Err("tuning needs at least one seed".into());
    }
    check_targets(target_by_seed, (*seeds).max(*max_seeds))?;
    if factors.is_empty() || factors.iter().any(|f| !f.is_finite() || *f < 0.0) {
        return Err("factors must be finite and at least 0".into());
    }
    if min_gain.is_nan() || *min_gain < 0.0 {
        return Err(format!("min gain {min_gain} below 0").into());
    }
    objective.check()?;
    let both = *objective == Objective::ShippedFirst;
    if both && (*seeds).max(*max_seeds) < 2 {
        return Err("shipped-first needs at least two seeds a trial".into());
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
        if !knob.tunable(eq) || !(types.is_empty() || types.iter().any(|t| t == id)) {
            continue;
        }
        order.push((id.to_string(), knob.weight(eq) * *n as f64));
    }
    if let Some(t) = types.iter().find(|t| !order.iter().any(|o| &o.0 == *t)) {
        return Err(format!("{t}: not an equipment type in the line with {}", knob.what()).into());
    }
    order.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    // a factor on the type's intervals, or the bound's where that is less
    let bounded = |id: &str, f: f64| match max_stretch {
        Some(most) => {
            let eq = &s.fab.equipment[id];
            let room = room(first.and_then(|e| e.get(id)).unwrap_or(eq), eq, *most);
            if f == 0.0 || f > room { room } else { f }
        }
        None => f,
    };
    let paired = both || *max_seeds > *seeds;
    let most = (*max_seeds).max(*seeds);
    let mut current: BTreeMap<String, f64> = order.iter().map(|o| (o.0.clone(), 1.0)).collect();
    // the runs of `factors` on seeds `from` .. `from + n` (None: a plan no longer fits)
    let evaluate = |factors: &BTreeMap<String, f64>, from: u64, n: u32| -> Result<Option<Vec<Run>>, BoxError> {
        let mut equipment = s.fab.equipment.clone();
        for (id, &f) in factors {
            match knob.scale(&s.fab.equipment[id], f) {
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
        cache.runs(&s, &scenarios, &equipment, &tool_group).map(Some)
    };
    // `t` on at least `n` seeds
    let extend = |t: &mut PmTrial, n: usize| -> Result<(), BoxError> {
        let have = t.runs.len();
        if have < n {
            let more = evaluate(&t.factors, opts.seed + have as u64, (n - have) as u32)?.expect("tried before");
            t.runs.extend(more);
            refresh(t);
        }
        Ok(())
    };
    let mut trials: Vec<PmTrial> = Vec::new();
    let given = evaluate(&current, opts.seed, *seeds)?.ok_or("the PMs as given do not fit")?;
    let target = target_shipped.unwrap_or((1.0 - max_loss) * shipped_mean(&given));
    let given_ok = if by_seed { seed_gap(&given, target_by_seed).0 >= 0.0 } else { shipped_mean(&given) >= target };
    let given = trial_of(&current, None, given, (target_shipped.is_none() && !by_seed) || given_ok);
    progress(&given);
    trials.push(given);
    let mut best = 0;
    let value = |r: &Run| figure(*objective, r);
    let score = |t: &PmTrial| mean_of(t.runs.iter().map(value)).unwrap_or(f64::INFINITY);
    // what `min_gain` is a share of: lots and hours together may add up to
    // nothing, so there the lots
    let size = |runs: &[Run]| match objective {
        Objective::Worth(_) | Objective::WorthLead(_) => shipped_mean(runs),
        _ => mean_of(runs.iter().map(value)).map_or(f64::INFINITY, f64::abs),
    };
    // whether `t` beats `trials[reference]` (and ships enough); sets t.feasible
    let decide = |t: &mut PmTrial, reference: usize, trials: &mut Vec<PmTrial>| -> Result<bool, BoxError> {
        let tried = t.factors.clone();
        Ok(if paired {
            loop {
                let n = t.runs.len();
                extend(&mut trials[reference], n)?;
                extend(&mut trials[0], n)?;
                let (r, g) = (&trials[reference].runs[..n], &trials[0].runs[..n]);
                let (ds, hs, loss) = match target_shipped {
                    _ if by_seed => {
                        let (d, h) = seed_gap(&t.runs, target_by_seed);
                        (d, h, 0.0)
                    }
                    Some(x) => (shipped_mean(&t.runs), ci95_of(&t.runs, |r| Some(r.shipped as f64)), *x),
                    None => {
                        let (d, h) = paired_difference(g, &t.runs, |r| Some(r.shipped as f64)).expect("the same seeds");
                        (d, h, -max_loss * shipped_mean(g))
                    }
                };
                t.feasible = ds >= loss;
                let cut = -min_gain * size(r);
                let Some((dc, hc)) = paired_difference(r, &t.runs, value) else { break false };
                let (clearly_better, not_better) = if both {
                    let shipped = |r: &Run| Some(r.shipped as f64);
                    let lots = paired_difference(r, &t.runs, shipped).expect("the same seeds");
                    let verdict = shipped_first(lots, Some((dc, hc)), min_gain * shipped_mean(r), cut);
                    (verdict == Some(true), verdict == Some(false))
                } else {
                    (hc.is_some_and(|h| dc + h < cut), hc.is_some_and(|h| dc - h > cut || (h == 0.0 && dc >= cut)))
                };
                let shipping_clear = clear_of(ds, hs, loss);
                if not_better || (shipping_clear && !t.feasible) {
                    break false;
                }
                if clearly_better && shipping_clear {
                    break true;
                }
                if n >= most as usize {
                    break clearly_better && t.feasible;
                }
                let more = (*seeds).min(most - n as u32);
                t.runs.extend(evaluate(&tried, opts.seed + n as u64, more)?.expect("fits"));
                refresh(t);
            }
        } else {
            t.feasible =
                if by_seed { seed_gap(&t.runs, target_by_seed).0 >= 0.0 } else { shipped_mean(&t.runs) >= target };
            let least = score(&trials[reference]);
            let most = match objective {
                Objective::Worth(_) | Objective::WorthLead(_) => least - min_gain * size(&trials[reference].runs),
                _ => least * (1.0 - min_gain.copysign(least)),
            };
            t.feasible && score(t) < most
        })
    };
    let (mut start, plans, wafers_per_h) = if *from_plan {
        planned_factors(&s, &order, &tool_group, opts, *plan_group)?
    } else {
        (current.clone(), BTreeMap::new(), BTreeMap::new())
    };
    for (id, f) in &mut start {
        *f = bounded(id, *f);
    }
    if start != current {
        if let Some(runs) = evaluate(&start, opts.seed, *seeds)? {
            let mut t = trial_of(&start, None, runs, false);
            t.planned = true;
            let better = decide(&mut t, 0, &mut trials)?;
            progress(&t);
            trials.push(t);
            if better {
                best = trials.len() - 1;
                current.clone_from(&start);
            }
        }
    }
    for _ in 0..*passes {
        let mut kept = false;
        for (id, _) in &order {
            let mut pick: Option<usize> = None;
            let base = start[id];
            let mut tries: Vec<f64> = if base > 0.0 {
                factors.iter().map(|f| f * base).collect()
            } else {
                factors.iter().copied().filter(|&f| f > 0.0).chain(std::iter::once(1.0)).collect()
            };
            for f in &mut tries {
                *f = bounded(id, *f);
            }
            tries.dedup();
            let eq = &s.fab.equipment[id];
            let mut seen = vec![knob.scale(eq, current[id])];
            for f in tries {
                // the same equipment as one tried in this visit (a campaign rounds)
                let scaled = knob.scale(eq, f);
                if f == current[id] || seen.contains(&scaled) {
                    continue;
                }
                seen.push(scaled);
                let mut tried = current.clone();
                tried.insert(id.clone(), f);
                let Some(runs) = evaluate(&tried, opts.seed, *seeds)? else { continue };
                let mut t = trial_of(&tried, Some((id.clone(), f)), runs, false);
                let reference = pick.unwrap_or(best);
                let better = decide(&mut t, reference, &mut trials)?;
                progress(&t);
                trials.push(t);
                if better {
                    pick = Some(trials.len() - 1);
                }
            }
            if let Some(p) = pick {
                current.clone_from(&trials[p].factors);
                best = p;
                kept = true;
            }
        }
        if !kept {
            break;
        }
    }
    let best = trials[best].clone();
    let equipment = current
        .iter()
        .map(|(id, &f)| (id.clone(), knob.scale(&s.fab.equipment[id], f).expect("tried before")))
        .collect();
    let confirmed = if *confirm_seeds > 0 {
        let from = opts.seed + trials.iter().map(|t| t.runs.len()).max().unwrap_or(0) as u64;
        let ones = current.keys().map(|id| (id.clone(), 1.0)).collect();
        let mut given = trial_of(&ones, None, evaluate(&ones, from, *confirm_seeds)?.expect("fits"), true);
        given.feasible = target_shipped.is_none_or(|x| shipped_mean(&given.runs) >= x);
        let again = evaluate(&best.factors, from, *confirm_seeds)?.expect("tried before");
        let mut again = trial_of(&best.factors, best.changed.clone(), again, false);
        again.planned = best.planned;
        let need = target_shipped.unwrap_or((1.0 - max_loss) * shipped_mean(&given.runs));
        again.feasible = shipped_mean(&again.runs) >= need;
        Some((given, again))
    } else {
        None
    };
    Ok(PmTuned { trials, best, equipment, confirmed, plans, wafers_per_h })
}

/// Wafers each equipment type's tools process per calendar hour (mean over
/// its tools), from the track-outs of `events` (lot sizes by product, the
/// lot id up to its `-L`), over the time to the last event.
fn wafer_rates<'a>(
    s: &'a Setup,
    events: &[wafertwin_core::SimEvent],
    key_of: &'a BTreeMap<String, String>,
) -> BTreeMap<&'a str, f64> {
    let lot_size: BTreeMap<&str, u32> = s.fab.products.iter().map(|p| (p.id.as_str(), p.lot_size)).collect();
    let mut wafers: BTreeMap<&str, f64> = BTreeMap::new();
    for e in events.iter().filter(|e| e.kind == wafertwin_core::EventKind::TrackOut) {
        let (Some(tool), Some(lot)) = (e.tool_id.as_deref(), e.lot_id.as_deref()) else { continue };
        let Some(kind) = key_of.get(tool) else { continue };
        let product = lot.rsplit_once("-L").map_or(lot, |p| p.0);
        *wafers.entry(kind.as_str()).or_default() += f64::from(lot_size.get(product).copied().unwrap_or(25));
    }
    let hours = events.last().map_or(0.0, |e| e.t / 60.0);
    let mut tools: BTreeMap<&str, f64> = BTreeMap::new();
    for kind in key_of.values() {
        *tools.entry(kind.as_str()).or_default() += 1.0;
    }
    wafers.into_iter().filter(|_| hours > 0.0).map(|(k, w)| (k, w / (tools[k] * hours))).collect()
}

/// Factors by type, and the plans they come from.
type Planned = (BTreeMap<String, f64>, BTreeMap<String, PmPlan>, BTreeMap<String, f64>);

/// The planned factor of each type in `order` (1 where there is no plan)
/// and the plans, from failures fitted to one run with the PMs as given.
fn planned_factors(
    s: &Setup,
    order: &[(String, f64)],
    tool_group: &BTreeMap<String, String>,
    opts: &Options,
    plan_group: bool,
) -> Result<Planned, BoxError> {
    let mut factors: BTreeMap<String, f64> = order.iter().map(|o| (o.0.clone(), 1.0)).collect();
    let mut plans = BTreeMap::new();
    let can_plan = |id: &String| s.fab.equipment[id].mttr_h.is_some();
    if !order.iter().any(|o| can_plan(&o.0)) {
        return Ok((factors, plans, BTreeMap::new()));
    }
    let events = wafertwin_sim::run(s.input(&s.scenario), &s.registry)?;
    let eq_of: BTreeMap<&str, &str> = s.groups.iter().map(|g| (g.id.as_str(), g.equipment_type.as_str())).collect();
    let key_of: BTreeMap<String, String> =
        tool_group.iter().filter_map(|(tool, g)| Some((tool.clone(), eq_of.get(g.as_str())?.to_string()))).collect();
    let rates = wafer_rates(s, &events, &key_of);
    let mut seen: BTreeMap<String, PmGroup> = BTreeMap::new();
    if plan_group {
        let groups = |id: &str| s.groups.iter().filter(|g| g.equipment_type == id).count().max(1);
        for d in down_times(&events, Some(&key_of))? {
            let (Some(load), Some(job_h)) = (d.load, d.job_h) else { continue };
            let n = (d.tools as f64 / groups(&d.key) as f64).round() as u32;
            let mut g = PmGroup::new(n.max(1), load, job_h);
            g.variation = d.variation.unwrap_or(1.0);
            g.together = !s.scenario.pm_stagger;
            seen.insert(d.key, g);
        }
    }
    // per type: the most frequent plan's interval in hours (wafers at the
    // type's rate), duration, restoration and clock, and the repair time
    let mut wanted = Vec::new();
    for (id, _) in order {
        let eq = &s.fab.equipment[id];
        let Some(mttr) = wafertwin_equipment::mean_ttr_h(eq) else { continue };
        let rate = rates.get(id.as_str()).copied().unwrap_or(0.0);
        let hours = |m: &wafertwin_core::Maintenance| match (m.every_h, m.every_wafers) {
            (Some(h), _) => h,
            (None, Some(w)) if rate > 0.0 => f64::from(w) / rate,
            _ => f64::INFINITY,
        };
        let Some(main) = eq.pm.iter().filter(|m| m.at_drift.is_none()).min_by(|a, b| hours(a).total_cmp(&hours(b)))
        else {
            continue;
        };
        let every = hours(main);
        if !every.is_finite() {
            continue; // counted in wafers on tools that processed none
        }
        let (r, clock) = match (main.as_good_as_new, main.restoration) {
            (true, _) => (1.0, PmClock::Stops),
            (false, Some(r)) => (r, PmClock::Stops),
            (false, None) => (0.0, PmClock::Runs),
        };
        wanted.push((id.clone(), every, main.duration_h, r, clock, mttr));
    }
    let mut fitted: Vec<((u64, bool), Vec<wafertwin_analytics::FailureFit>)> = Vec::new();
    for (id, every, pm_h, r, clock, mttr) in wanted {
        let at = (r.to_bits(), clock == PmClock::Runs);
        if !fitted.iter().any(|f| f.0 == at) {
            let o = FitOptions::default().with(|o| {
                o.pm_clock = clock;
                o.restoration = Some(r);
            });
            fitted.push((at, fit_failures_with(&events, Some(&key_of), &o)?));
        }
        let fits = &fitted.iter().find(|f| f.0 == at).expect("fitted").1;
        let Some(fit) = fits.iter().find(|f| f.key == id) else { continue };
        let plan = plan_pm(
            fit,
            &PmPlanOptions::new(mttr, pm_h).with(|o| {
                o.restoration = Some(r);
                o.pm_clock = clock;
                o.seed = opts.seed;
                o.group = seen.get(&id).copied();
            }),
        );
        let f = match (plan.advice, plan.every_h) {
            (PmAdvice::Pm, Some(h)) => h / every,
            (PmAdvice::NoGain | PmAdvice::NoAgeing, _) => 0.0,
            _ => 1.0,
        };
        if scale_pm(&s.fab.equipment[&id], f).is_some() {
            factors.insert(id.clone(), f);
        }
        plans.insert(id, plan);
    }
    let rates = rates.into_iter().map(|(k, r)| (k.to_string(), r)).collect();
    Ok((factors, plans, rates))
}

/// A trial of `runs` (by seed) with their means.
fn trial_of(
    factors: &BTreeMap<String, f64>,
    changed: Option<(String, f64)>,
    runs: Vec<Run>,
    feasible: bool,
) -> PmTrial {
    let mut t =
        PmTrial { factors: factors.clone(), changed, planned: false, shipped: 0, cycle_time_h: None, feasible, runs };
    refresh(&mut t);
    t
}

/// `t`'s means after its runs changed.
fn refresh(t: &mut PmTrial) {
    t.shipped = shipped_mean(&t.runs).round() as usize;
    t.cycle_time_h = mean_of(t.runs.iter().map(|r| r.cycle_time_h));
}

#[cfg(test)]
mod tests {
    use super::shipped_first;

    #[test]
    fn lots_decide_where_clear_and_hours_where_not() {
        let faster = Some((-5.0, Some(2.0)));
        let slower = Some((5.0, Some(2.0)));
        // clearly more or fewer lots, whatever the hours
        assert_eq!(shipped_first((10.0, Some(4.0)), slower, 0.0, 0.0), Some(true));
        assert_eq!(shipped_first((-10.0, Some(4.0)), faster, 0.0, 0.0), Some(false));
        // unclear lots: clearly shorter hours, unless the mean loses lots
        assert_eq!(shipped_first((2.0, Some(4.0)), faster, 0.0, 0.0), Some(true));
        assert_eq!(shipped_first((-2.0, Some(4.0)), faster, 0.0, 0.0), None);
        assert_eq!(shipped_first((2.0, Some(4.0)), slower, 0.0, 0.0), None);
        assert_eq!(shipped_first((2.0, Some(4.0)), Some((-1.0, Some(2.0))), 0.0, 0.0), None);
        // the least gains: 8 lots or 4 h
        assert_eq!(shipped_first((10.0, Some(4.0)), slower, 8.0, -4.0), None);
        assert_eq!(shipped_first((10.0, Some(4.0)), faster, 8.0, -4.0), None);
        // the same lots on every seed, and one seed
        assert_eq!(shipped_first((0.0, Some(0.0)), faster, 0.0, 0.0), Some(true));
        assert_eq!(shipped_first((10.0, None), Some((-5.0, None)), 0.0, 0.0), None);
    }
}
