//! What each cause of downtime costs the line ([`downtime_costs`]).

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use wafertwin_core::{EquipmentType, Scenario, SetupChange};

use super::{BoxError, Options, Run, mean_of, paired_difference, run_once, setup, shipped_mean};

/// A cause of downtime that [`downtime_costs`] takes away.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[non_exhaustive]
pub enum Cause {
    /// PMs by time or wafers (plans due on drift stay).
    Pm,
    /// Failures (and their repairs).
    Failures,
    /// Setups: every change of setup state takes no time.
    Setups,
}

/// The setups of one equipment type's steps.
#[derive(Default)]
struct Setups {
    /// The setup states its steps need.
    states: BTreeSet<String>,
    /// Some step's own setup time (used where the matrix has no entry) is above 0.
    step_time: bool,
}

impl Cause {
    /// The cause's name (`pm`, `failures`).
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Cause::Pm => "pm",
            Cause::Failures => "failures",
            Cause::Setups => "setups",
        }
    }

    /// `eq` without this cause; `None` when it has none. A type without
    /// setups loses its setup matrix for a zero change into each state its
    /// steps need (the campaigns go with it).
    fn remove(self, eq: &EquipmentType, setups: &Setups) -> Option<EquipmentType> {
        let mut out = eq.clone();
        match self {
            Cause::Pm => {
                out.pm.retain(|m| m.every_h.is_none() && m.every_wafers.is_none());
                (out.pm.len() < eq.pm.len()).then_some(out)
            }
            Cause::Failures => {
                if !matches!((eq.mtbf_h, eq.mttr_h), (Some(a), Some(b)) if a != 0.0 && b != 0.0) {
                    return None;
                }
                out.mtbf_h = None;
                Some(out)
            }
            Cause::Setups => {
                let timed = setups.step_time || eq.setup_changes.iter().any(|c| c.setup_min > 0.0);
                if setups.states.is_empty() || !timed {
                    return None;
                }
                out.setup_changes = setups
                    .states
                    .iter()
                    .map(|s| {
                        let mut c = SetupChange::default();
                        c.to = s.clone();
                        c
                    })
                    .collect();
                Some(out)
            }
        }
    }
}

impl std::str::FromStr for Cause {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, String> {
        match s {
            "pm" => Ok(Cause::Pm),
            "failures" => Ok(Cause::Failures),
            "setups" => Ok(Cause::Setups),
            other => Err(format!("{other:?} is not pm, failures or setups")),
        }
    }
}

/// What [`downtime_costs`] takes away, and on how many seeds.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct DowntimeOptions {
    /// Equipment types (empty: every type in the line with the cause).
    pub types: Vec<String>,
    /// Causes (empty: all).
    pub causes: Vec<Cause>,
    /// Seeds per case (`Options::seed` and the next ones, the same in
    /// every case: the comparisons are paired).
    pub seeds: u32,
}

impl Default for DowntimeOptions {
    fn default() -> Self {
        Self { types: Vec::new(), causes: Vec::new(), seeds: 3 }
    }
}

impl DowntimeOptions {
    /// Returns the value after `f` changed it (the type is `#[non_exhaustive]`).
    #[must_use]
    pub fn with(mut self, f: impl FnOnce(&mut Self)) -> Self {
        f(&mut self);
        self
    }
}

/// What one cause on one type (or on all, `type_id` `None`) costs.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct DowntimeCost {
    /// The equipment type; `None`: the cause taken from every type at once.
    pub type_id: Option<String>,
    /// The cause.
    pub cause: Cause,
    /// Tools of the type in the line (all tools with the cause for `None`).
    pub tools: usize,
    /// Mean cycle time with the cause minus without it, hours (paired by seed).
    pub cycle_time_h: Option<f64>,
    /// Half-width of its 95 % interval (Student's t over the seeds).
    pub cycle_time_ci95: Option<f64>,
    /// Lots shipped without the cause minus with it (mean over the seeds).
    pub shipped: f64,
    /// Half-width of its 95 % interval.
    pub shipped_ci95: Option<f64>,
    /// The runs without the cause, by seed.
    pub runs: Vec<Run>,
}

/// What [`downtime_costs`] found.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct Downtime {
    /// The runs as given, by seed.
    pub baseline: Vec<Run>,
    /// Per cause, every type at once, then each type, most cycle time first.
    pub costs: Vec<DowntimeCost>,
}

impl Downtime {
    /// Mean cycle time as given, hours.
    #[must_use]
    pub fn cycle_time_h(&self) -> Option<f64> {
        mean_of(self.baseline.iter().map(|r| r.cycle_time_h))
    }

    /// Mean lots shipped as given.
    #[must_use]
    pub fn shipped(&self) -> f64 {
        shipped_mean(&self.baseline)
    }
}

/// A case: the type (`None`: all), the cause, the equipment without it, the tools.
type Case = (Option<String>, Cause, BTreeMap<String, EquipmentType>, usize);

/// Takes each cause of downtime away from each equipment type in turn (and
/// from all types at once) and runs the line on the same seeds: the paired
/// differences in cycle time and lots shipped are what the cause costs
/// there. Failures go with their repairs; PMs by time or wafers go, plans
/// due on drift stay; setups take no time (states still change). Each tool draws from its own random streams, so the
/// other tools see the same numbers. `progress` sees each case as it ends.
pub fn downtime_costs(
    spec: &Path,
    opts: &Options,
    options: &DowntimeOptions,
    progress: &mut dyn FnMut(&DowntimeCost),
) -> Result<Downtime, BoxError> {
    if options.seeds == 0 {
        return Err("downtime needs at least one seed".into());
    }
    let s = setup(spec, opts)?;
    let tool_group: BTreeMap<String, String> =
        s.line.placements.iter().map(|p| (p.tool_id.clone(), p.tool_group.clone())).collect();
    let eq_of: BTreeMap<&str, &str> = s.groups.iter().map(|g| (g.id.as_str(), g.equipment_type.as_str())).collect();
    let mut tools: BTreeMap<&str, usize> = BTreeMap::new();
    for p in &s.line.placements {
        if let Some(e) = eq_of.get(p.tool_group.as_str()) {
            *tools.entry(e).or_default() += 1;
        }
    }
    if let Some(t) = options.types.iter().find(|t| !tools.contains_key(t.as_str())) {
        return Err(format!("{t}: not an equipment type in the line").into());
    }
    let mut setups: BTreeMap<&str, Setups> = BTreeMap::new();
    for step in s.fab.routes.values().flat_map(|r| &r.steps) {
        let (Some(state), Some(&ty)) = (&step.setup, eq_of.get(step.tool_group.as_str())) else { continue };
        let e = setups.entry(ty).or_default();
        e.states.insert(state.clone());
        e.step_time |= step.setup_min > 0.0;
    }
    let none = Setups::default();
    let causes = if options.causes.is_empty() {
        vec![Cause::Pm, Cause::Failures, Cause::Setups]
    } else {
        options.causes.clone()
    };
    let chosen = |id: &str| options.types.is_empty() || options.types.iter().any(|t| t == id);
    // the cases: (type or all, cause, equipment, tools)
    let mut cases: Vec<Case> = Vec::new();
    for &cause in &causes {
        let mut all = s.fab.equipment.clone();
        let mut each = Vec::new();
        let mut n_all = 0;
        for (&id, &n) in &tools {
            let su = setups.get(id).unwrap_or(&none);
            let Some(eq) = s.fab.equipment.get(id).and_then(|e| cause.remove(e, su)) else { continue };
            if !chosen(id) {
                continue;
            }
            all.insert(id.to_string(), eq.clone());
            n_all += n;
            let mut one = s.fab.equipment.clone();
            one.insert(id.to_string(), eq);
            each.push((Some(id.to_string()), cause, one, n));
        }
        if each.is_empty() {
            continue;
        }
        if each.len() > 1 {
            cases.push((None, cause, all, n_all));
        }
        cases.extend(each);
    }
    let seeds: Vec<Scenario> = (0..u64::from(options.seeds))
        .map(|k| {
            let mut sc = s.scenario.clone();
            sc.seed = opts.seed + k;
            sc
        })
        .collect();
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get());
    // every (case, seed) as one job; case usize::MAX: the baseline
    let jobs: Vec<(usize, usize)> =
        std::iter::once(usize::MAX).chain(0..cases.len()).flat_map(|c| (0..seeds.len()).map(move |k| (c, k))).collect();
    let mut runs: Vec<Vec<Option<Run>>> = vec![vec![None; seeds.len()]; cases.len() + 1];
    let mut costs = Vec::new();
    let mut reported = 0;
    let mut baseline: Vec<Run> = Vec::new();
    for chunk in jobs.chunks(threads) {
        let done: Vec<Result<Run, BoxError>> = std::thread::scope(|scope| {
            let handles: Vec<_> = chunk
                .iter()
                .map(|&(c, k)| {
                    let eq = if c == usize::MAX { &s.fab.equipment } else { &cases[c].2 };
                    let (s, sc, tool_group) = (&s, &seeds[k], &tool_group);
                    scope.spawn(move || run_once(s, sc, eq, tool_group).map(|r| r.0))
                })
                .collect();
            handles.into_iter().map(|h| h.join().unwrap_or_else(|_| Err("a run panicked".into()))).collect()
        });
        for (&(c, k), r) in chunk.iter().zip(done) {
            let slot = if c == usize::MAX { 0 } else { c + 1 };
            runs[slot][k] = Some(r?);
        }
        if baseline.is_empty() && runs[0].iter().all(Option::is_some) {
            baseline = runs[0].iter().flatten().cloned().collect();
        }
        // report the cases done, in order
        while reported < cases.len() && runs[reported + 1].iter().all(Option::is_some) {
            let without: Vec<Run> = runs[reported + 1].iter().flatten().cloned().collect();
            let (ty, cause, _, n) = &cases[reported];
            let ct = paired_difference(&without, &baseline, |r| r.cycle_time_h);
            let sh = paired_difference(&baseline, &without, |r| Some(r.shipped as f64));
            let cost = DowntimeCost {
                type_id: ty.clone(),
                cause: *cause,
                tools: *n,
                cycle_time_h: ct.map(|c| c.0),
                cycle_time_ci95: ct.and_then(|c| c.1),
                shipped: sh.map_or(0.0, |c| c.0),
                shipped_ci95: sh.and_then(|c| c.1),
                runs: without,
            };
            progress(&cost);
            costs.push(cost);
            reported += 1;
        }
    }
    // per cause: all first, then the types by cycle time cost
    let key = |c: &DowntimeCost| (c.cause, c.type_id.is_some(), -c.cycle_time_h.unwrap_or(f64::NEG_INFINITY));
    costs.sort_by(|a, b| {
        let (x, y) = (key(a), key(b));
        x.0.cmp(&y.0).then(x.1.cmp(&y.1)).then(x.2.total_cmp(&y.2)).then_with(|| a.type_id.cmp(&b.type_id))
    });
    Ok(Downtime { baseline, costs })
}
