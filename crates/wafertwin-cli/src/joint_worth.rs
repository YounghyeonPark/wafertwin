//! The PMs and the release-control limit for several worths of an hour
//! ([`crate::JointTuning::worths`]).

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::Path;

use wafertwin_core::{EquipmentType, ReleaseControl, Scenario};

use super::{
    BoxError, Control, JointTrial, JointTuning, Objective, Options, Run, SetGain, Setup, paired_difference,
    release_trial, runs_of, setup,
};
use crate::pm::tune_pm_cached;

/// The PMs and the limit for one worth of an hour: of all those tried, for
/// any of the worths and by the search itself, the ones worth most.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct JointWorth {
    /// Lots an hour of mean cycle time is worth.
    pub worth: f64,
    /// The equipment types that differ from the spec's (id -> type).
    pub equipment: BTreeMap<String, EquipmentType>,
    /// The limit (`None`: no release control).
    pub limit: Option<f64>,
    /// What they gain against the baseline; `more`: against those of the
    /// worth before (first: the baseline).
    pub gain: SetGain,
    /// That in lots, an hour at its worth: the mean and its 95 % half-width.
    pub value: Option<(f64, Option<f64>)>,
    /// Hours of lead time (planned release to ship) saved, with the 95 %
    /// half-width: a limit cuts the cycle time by holding lots back, which
    /// the worth does not see.
    pub lead_time_saved: Option<(f64, Option<f64>)>,
    /// The gain on [`JointTuning::confirm_seeds`] later seeds.
    pub confirmed: Option<SetGain>,
    /// That in lots.
    pub confirmed_value: Option<(f64, Option<f64>)>,
    /// The lead time saved on them.
    pub confirmed_lead_time_saved: Option<(f64, Option<f64>)>,
}

/// Runs by line and seed, so that no search repeats one.
#[derive(Default)]
pub(crate) struct RunCache(RefCell<HashMap<(u64, u64), Run>>);

impl RunCache {
    /// The runs of `scenarios` on `s` with `equipment`, those not yet run in parallel.
    pub(crate) fn runs(
        &self,
        s: &Setup,
        scenarios: &[Scenario],
        equipment: &BTreeMap<String, EquipmentType>,
        tool_group: &BTreeMap<String, String>,
    ) -> Result<Vec<Run>, BoxError> {
        let line = serde_json::to_string(equipment)?;
        let keys = scenarios
            .iter()
            .map(|sc| {
                let mut any = sc.clone();
                any.seed = 0;
                let mut h = DefaultHasher::new();
                line.hash(&mut h);
                serde_json::to_string(&any)?.hash(&mut h);
                Ok((h.finish(), sc.seed))
            })
            .collect::<Result<Vec<_>, BoxError>>()?;
        let new: Vec<usize> = (0..keys.len()).filter(|&i| !self.0.borrow().contains_key(&keys[i])).collect();
        let todo: Vec<Scenario> = new.iter().map(|&i| scenarios[i].clone()).collect();
        let done = runs_of(s, &todo, equipment, tool_group, crate::threads())?;
        let mut held = self.0.borrow_mut();
        held.extend(new.iter().map(|&i| keys[i]).zip(done.into_iter().map(|d| d.0)));
        Ok(keys.iter().map(|k| held[k].clone()).collect())
    }
}

/// PMs and a limit tried, with their runs from the options' seed on.
struct Point {
    equipment: BTreeMap<String, EquipmentType>,
    limit: Option<f64>,
    runs: Vec<Run>,
}

/// The points tried so far.
pub(crate) struct Search<'a> {
    pub spec: &'a Path,
    /// The options without release control.
    pub base: &'a Options,
    pub tuning: &'a JointTuning,
    pub cache: &'a RunCache,
    /// The spec's types.
    pub given: &'a BTreeMap<String, EquipmentType>,
    /// The baseline, on every seed a point may get.
    pub baseline: &'a [Run],
    points: Vec<Point>,
}

impl<'a> Search<'a> {
    pub(crate) fn new(
        spec: &'a Path,
        base: &'a Options,
        tuning: &'a JointTuning,
        cache: &'a RunCache,
        given: &'a BTreeMap<String, EquipmentType>,
        baseline: &'a [Run],
    ) -> Self {
        let start = Point { equipment: BTreeMap::new(), limit: None, runs: baseline.to_vec() };
        Self { spec, base, tuning, cache, given, baseline, points: vec![start] }
    }

    fn find(&self, equipment: &BTreeMap<String, EquipmentType>, limit: Option<f64>) -> Option<usize> {
        self.points.iter().position(|p| p.limit == limit && p.equipment == *equipment)
    }

    /// Adds a point with its runs (the more of two).
    pub(crate) fn add(&mut self, equipment: &BTreeMap<String, EquipmentType>, limit: Option<f64>, runs: &[Run]) {
        let equipment = self.changed(equipment);
        match self.find(&equipment, limit) {
            Some(i) if self.points[i].runs.len() >= runs.len() => {}
            Some(i) => self.points[i].runs = runs.to_vec(),
            None => self.points.push(Point { equipment, limit, runs: runs.to_vec() }),
        }
    }

    /// Those of `equipment` that differ from the spec's.
    fn changed(&self, equipment: &BTreeMap<String, EquipmentType>) -> BTreeMap<String, EquipmentType> {
        equipment
            .iter()
            .filter(|(id, e)| self.given.get(*id) != Some(*e))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect()
    }

    /// The base options with a point's types.
    fn options(&self, equipment: &BTreeMap<String, EquipmentType>) -> Options {
        let mut o = self.base.clone();
        o.equipment.extend(equipment.clone());
        o
    }

    /// The runs at each of `limits` on seeds `from` .. `from + n`.
    fn simulate(
        &self,
        equipment: &BTreeMap<String, EquipmentType>,
        limits: &[Option<f64>],
        from: u64,
        n: u32,
    ) -> Result<Vec<Vec<Run>>, BoxError> {
        if limits.is_empty() || n == 0 {
            return Ok(vec![Vec::new(); limits.len()]);
        }
        let s = setup(self.spec, &self.options(equipment))?;
        let tool_group = s.line.placements.iter().map(|p| (p.tool_id.clone(), p.tool_group.clone())).collect();
        let mut scenarios = Vec::new();
        for &limit in limits {
            for k in 0..u64::from(n) {
                let mut sc = s.scenario.clone();
                sc.seed = from + k;
                sc.release_control = limit.map(|l| {
                    let mut c = ReleaseControl::default();
                    c.bottleneck.clone_from(&self.base.bottleneck);
                    match self.tuning.release.control {
                        Control::Conwip => c.wip_lots = Some(l as u32),
                        Control::Workload => c.bottleneck_h = Some(l),
                    }
                    c
                });
                scenarios.push(sc);
            }
        }
        let runs = self.cache.runs(&s, &scenarios, &s.fab.equipment, &tool_group)?;
        Ok(runs.chunks(n as usize).map(<[Run]>::to_vec).collect())
    }

    /// What `runs` are worth more than the baseline, an hour at `w` lots.
    fn value(&self, w: f64, runs: &[Run]) -> f64 {
        Objective::Worth(w).worth(runs, self.baseline).map_or(f64::NEG_INFINITY, |d| d.0)
    }

    /// The point worth most at `w` (the first of equals). One not run on
    /// every seed of the baseline gets more until it is, or another leads.
    fn best(&mut self, w: f64) -> Result<usize, BoxError> {
        loop {
            let mut top = 0;
            for i in 1..self.points.len() {
                if self.value(w, &self.points[i].runs) > self.value(w, &self.points[top].runs) {
                    top = i;
                }
            }
            let have = self.points[top].runs.len();
            let left = self.baseline.len() - have.min(self.baseline.len());
            if left == 0 {
                return Ok(top);
            }
            let n = (self.tuning.release.seeds as usize).min(left) as u32;
            let p = &self.points[top];
            let more = self.simulate(&p.equipment, &[p.limit], self.base.seed + have as u64, n)?.remove(0);
            self.points[top].runs.extend(more);
        }
    }

    /// A limit the control can have.
    fn round(&self, limit: f64) -> f64 {
        match self.tuning.release.control {
            Control::Conwip => limit.round().max(1.0),
            Control::Workload => limit.max(0.25),
        }
    }

    /// Searches the limit worth most at `w` with `equipment`: from `start`
    /// a grid of halves and doubles, longer at an end that is best, then
    /// the geometric means beside the best until they are within the tolerance.
    fn search_limit(
        &mut self,
        equipment: &BTreeMap<String, EquipmentType>,
        start: f64,
        w: f64,
        progress: &mut dyn FnMut(JointTrial<'_>),
    ) -> Result<(), BoxError> {
        let seeds = self.tuning.release.seeds;
        // limits tried here, in order, with their values on the first seeds
        let mut tried: Vec<(f64, f64)> = Vec::new();
        let mut next: Vec<f64> = [0.25, 0.5, 1.0, 2.0, 4.0].map(|f| f * start).to_vec();
        let step = 1.0 + self.tuning.release.tolerance;
        let mut free: Vec<Run> = Vec::new();
        loop {
            let mut limits: Vec<Option<f64>> = Vec::new();
            for l in next.drain(..) {
                let l = self.round(l);
                if !limits.contains(&Some(l)) && !tried.iter().any(|t| t.0 == l) {
                    limits.push(Some(l));
                }
            }
            if limits.is_empty() {
                return Ok(());
            }
            if tried.is_empty() {
                limits.push(None);
            }
            let new: Vec<Option<f64>> = limits
                .iter()
                .copied()
                .filter(|&l| self.find(equipment, l).is_none_or(|i| self.points[i].runs.len() < seeds as usize))
                .collect();
            let runs = self.simulate(equipment, &new, self.base.seed, seeds)?;
            for (&l, runs) in new.iter().zip(&runs) {
                progress(JointTrial::WorthRelease(w, &release_trial(l, runs.clone(), true)));
                self.add(equipment, l, runs);
            }
            for l in limits {
                let i = self.find(equipment, l).expect("just run");
                let first = &self.points[i].runs[..seeds as usize];
                match l {
                    Some(l) => tried.push((l, self.value(w, first))),
                    None => free = first.to_vec(),
                }
            }
            tried.sort_by(|a, b| a.0.total_cmp(&b.0));
            let mut top = 0;
            for i in 1..tried.len() {
                if tried[i].1 > tried[top].1 {
                    top = i;
                }
            }
            let l = tried[top].0;
            let binds = |s: &Self| {
                let i = s.find(equipment, Some(l)).expect("just run");
                !s.points[i].runs[..seeds as usize]
                    .iter()
                    .zip(&free)
                    .all(|(a, b)| a.shipped == b.shipped && a.cycle_time_h == b.cycle_time_h)
            };
            if top == 0 && self.round(l / 2.0) < l {
                next.extend([l / 2.0, l / 4.0]);
            } else if top + 1 == tried.len() && l < 1e6 && binds(self) {
                next.extend([l * 2.0, l * 4.0]);
            } else {
                let beside = [top.checked_sub(1), Some(top + 1).filter(|&i| i < tried.len())];
                for other in beside.into_iter().flatten().map(|i| tried[i].0) {
                    if (other / l).max(l / other) > step {
                        next.push((l * other).sqrt());
                    }
                }
            }
        }
    }

    /// The PMs and the limit for each worth, the least first: for each, from
    /// the best point so far, PM search and limit search in turn; then for
    /// each the best of all points. `later`: seeds from and the baseline's
    /// runs on them.
    pub(crate) fn worths(
        mut self,
        later: Option<(u64, &[Run])>,
        progress: &mut dyn FnMut(JointTrial<'_>),
    ) -> Result<Vec<JointWorth>, BoxError> {
        let mut worths = self.tuning.worths.clone();
        worths.sort_by(f64::total_cmp);
        worths.dedup();
        for &w in &worths {
            let mut at = self.best(w)?;
            for _ in 0..self.tuning.rounds {
                let (mut equipment, limit) = (self.points[at].equipment.clone(), self.points[at].limit);
                let pm = &self.tuning.pm;
                let types = tunable_types(self.tuning, self.given, &equipment);
                if pm.types.is_empty() || !types.is_empty() {
                    let mut o = self.options(&equipment);
                    limited(&mut o, self.tuning.release.control, limit);
                    let pm = pm.clone().with(|t| {
                        t.types = types;
                        t.objective = Objective::Worth(w);
                        // the worth prices the lots lost
                        t.target_shipped = Some(0.0);
                        t.target_by_seed = Vec::new();
                        t.confirm_seeds = 0;
                    });
                    let found =
                        tune_pm_cached(self.spec, &o, &pm, self.cache, &mut |t| progress(JointTrial::WorthPm(w, t)))?;
                    equipment.extend(found.equipment);
                    equipment = self.changed(&equipment);
                    self.add(&equipment, limit, &found.best.runs);
                }
                let start = limit.or_else(|| {
                    let of = |p: &&Point| self.value(w, &p.runs);
                    let limits = self.points.iter().filter(|p| p.limit.is_some());
                    limits.max_by(|a, b| of(a).total_cmp(&of(b))).and_then(|p| p.limit)
                });
                self.search_limit(&equipment, start.unwrap_or(24.0), w, progress)?;
                let next = self.best(w)?;
                if next == at {
                    break;
                }
                at = next;
            }
        }
        // a point that got more seeds for one worth may no longer lead for another
        let chosen = loop {
            let ran = |s: &Self| s.points.iter().map(|p| p.runs.len()).sum::<usize>();
            let before = ran(&self);
            let chosen = worths.iter().map(|&w| self.best(w)).collect::<Result<Vec<_>, _>>()?;
            if ran(&self) == before {
                break chosen;
            }
        };
        let mut out: Vec<JointWorth> = Vec::new();
        let lead = |given: &[Run], with: &[Run]| paired_difference(with, given, |r| r.lead_time_h);
        for (&w, &i) in worths.iter().zip(&chosen) {
            let p = &self.points[i];
            let before = out.last().map_or(self.baseline, |b| b.gain.runs.as_slice());
            let gain = SetGain::new(self.baseline, before, p.runs.clone());
            let mut v = JointWorth {
                worth: w,
                equipment: p.equipment.clone(),
                limit: p.limit,
                value: Objective::Worth(w).worth(&gain.runs, self.baseline),
                lead_time_saved: lead(self.baseline, &gain.runs),
                gain,
                confirmed: None,
                confirmed_value: None,
                confirmed_lead_time_saved: None,
            };
            if let Some((from, given)) = later {
                // the same point again comes from the cache
                let runs = self.simulate(&p.equipment, &[p.limit], from, given.len() as u32)?.remove(0);
                let before = out.last().and_then(|b| b.confirmed.as_ref()).map_or(given, |b| b.runs.as_slice());
                v.confirmed_value = Objective::Worth(w).worth(&runs, given);
                v.confirmed_lead_time_saved = lead(given, &runs);
                v.confirmed = Some(SetGain::new(given, before, runs));
            }
            out.push(v);
        }
        Ok(out)
    }
}

/// `opts` at `limit`.
pub(crate) fn limited(opts: &mut Options, control: Control, limit: Option<f64>) {
    match (control, limit) {
        (_, None) => {}
        (Control::Conwip, Some(l)) => opts.conwip = Some(l as u32),
        (Control::Workload, Some(l)) => opts.bottleneck_h = Some(l),
    }
}

/// The named types that have something left to scale (a type whose PMs were
/// dropped has not).
pub(crate) fn tunable_types(
    tuning: &JointTuning,
    given: &BTreeMap<String, EquipmentType>,
    equipment: &BTreeMap<String, EquipmentType>,
) -> Vec<String> {
    let pm = &tuning.pm;
    let left = |id: &&String| equipment.get(*id).or_else(|| given.get(*id)).is_none_or(|e| pm.knob.tunable(e));
    pm.types.iter().filter(left).cloned().collect()
}
