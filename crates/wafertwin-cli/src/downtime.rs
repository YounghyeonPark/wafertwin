//! What each cause of downtime costs the line ([`downtime_costs`]) and
//! what a tool more or shorter setups gain ([`improve_line`]).

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use wafertwin_core::{
    EquipmentType, FailureDist, Layout, Maintenance, PmMerge, Route, Scenario, SetupChange, ToolGroup,
};
use wafertwin_numeric::math;

use super::{
    BoxError, Options, Run, Setup, Tuned, Tuning, clear_of, mean_of, paired_difference, run_input, setup, shipped_mean,
    t95, tune_on, uncontrolled,
};
use crate::pm::{figure, shipped_first};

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
        on_models(eq, |e| self.remove_of(e, setups))
    }

    /// [`Cause::remove`] on one model.
    fn remove_of(self, eq: &EquipmentType, setups: &Setups) -> Option<EquipmentType> {
        let mut out = eq.clone();
        match self {
            Cause::Pm => {
                out.retain_pm(|m| m.every_h.is_none() && m.every_wafers.is_none());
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

/// `eq` with `f` done to the type and to each of its tools with a model of
/// its own ([`EquipmentType::map_models`]); `None` where `f` finds nothing to
/// change in any of them.
fn on_models(eq: &EquipmentType, f: impl Fn(&EquipmentType) -> Option<EquipmentType>) -> Option<EquipmentType> {
    let mut only_tools = None;
    let on_type = f(&eq.of_tool(""));
    let out = eq.map_models(|e| {
        f(e).map_or_else(
            || e.clone(),
            |x| {
                only_tools = Some((x.pm_merge.clone(), x.scrap_on_failure));
                x
            },
        )
    });
    let (merge, scrap) = only_tools?;
    let mut out = out;
    if on_type.is_none() {
        // found on a tool alone: what belongs to the type goes there
        (out.pm_merge, out.scrap_on_failure) = (merge, scrap);
    }
    Some(out)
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
    let variants: Vec<Variant> = cases.iter().map(|c| Variant::new(c.2.clone())).collect();
    let mut costs = Vec::new();
    let baseline = run_paired(&s, &variants, opts.seed, options.seeds, None, &mut |c, baseline, without| {
        let (ty, cause, _, n) = &cases[c];
        let ct = paired_difference(&without, baseline, |r| r.cycle_time_h);
        let sh = paired_difference(baseline, &without, |r| Some(r.shipped as f64));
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
    })?;
    // per cause: all first, then the types by cycle time cost
    let key = |c: &DowntimeCost| (c.cause, c.type_id.is_some(), -c.cycle_time_h.unwrap_or(f64::NEG_INFINITY));
    costs.sort_by(|a, b| {
        let (x, y) = (key(a), key(b));
        x.0.cmp(&y.0).then(x.1.cmp(&y.1)).then(x.2.total_cmp(&y.2)).then_with(|| a.type_id.cmp(&b.type_id))
    });
    Ok(Downtime { baseline, costs })
}

/// The spec's line with some parts replaced (`None`: the spec's).
#[derive(Clone)]
pub(crate) struct Variant {
    routes: Option<BTreeMap<String, Route>>,
    groups: Option<Vec<ToolGroup>>,
    line: Option<Layout>,
    equipment: BTreeMap<String, EquipmentType>,
}

impl Variant {
    pub(crate) fn new(equipment: BTreeMap<String, EquipmentType>) -> Self {
        Self { routes: None, groups: None, line: None, equipment }
    }
}

/// What [`run_paired`] calls with a case's index, the baseline's runs and the case's.
pub(crate) type CaseDone<'a> = dyn FnMut(usize, &[Run], Vec<Run>) + 'a;

/// Runs the spec's line and each variant on `seeds` seeds from `seed` (the
/// same in every case: the comparisons are paired), every (case, seed) as
/// one job on the available threads. `done` sees each variant's runs, by
/// seed, in order, with the baseline's; returns the baseline's. A `known`
/// baseline (the same seeds) is not run again.
pub(crate) fn run_paired(
    s: &Setup,
    variants: &[Variant],
    seed: u64,
    seeds: u32,
    known: Option<&[Run]>,
    done: &mut CaseDone<'_>,
) -> Result<Vec<Run>, BoxError> {
    let scenarios: Vec<Scenario> = (0..u64::from(seeds))
        .map(|k| {
            let mut sc = s.scenario.clone();
            sc.seed = seed + k;
            sc
        })
        .collect();
    let tool_group_of = |line: &Layout| -> BTreeMap<String, String> {
        line.placements.iter().map(|p| (p.tool_id.clone(), p.tool_group.clone())).collect()
    };
    let base_groups = tool_group_of(&s.line);
    let groups_of: Vec<Option<BTreeMap<String, String>>> =
        variants.iter().map(|v| v.line.as_ref().map(tool_group_of)).collect();
    let threads = crate::threads();
    // every (case, seed) as one job; case usize::MAX: the baseline
    let jobs: Vec<(usize, usize)> = known
        .is_none()
        .then_some(usize::MAX)
        .into_iter()
        .chain(0..variants.len())
        .flat_map(|c| (0..scenarios.len()).map(move |k| (c, k)))
        .collect();
    let mut runs: Vec<Vec<Option<Run>>> = vec![vec![None; scenarios.len()]; variants.len() + 1];
    let mut reported = 0;
    let mut baseline: Vec<Run> = known.map(<[Run]>::to_vec).unwrap_or_default();
    for chunk in jobs.chunks(threads) {
        let finished: Vec<Result<Run, BoxError>> = std::thread::scope(|scope| {
            let handles: Vec<_> = chunk
                .iter()
                .map(|&(c, k)| {
                    let sc = &scenarios[k];
                    let (input, tool_group) = if c == usize::MAX {
                        (s.input(sc), &base_groups)
                    } else {
                        let v = &variants[c];
                        let mut input = s.input_with(sc, &v.equipment);
                        if let Some(r) = &v.routes {
                            input.routes = r;
                        }
                        if let Some(g) = &v.groups {
                            input.tool_groups = g;
                        }
                        if let Some(l) = &v.line {
                            input.layout = l;
                        }
                        (input, groups_of[c].as_ref().unwrap_or(&base_groups))
                    };
                    scope.spawn(move || run_input(s, input, tool_group).map(|r| r.0))
                })
                .collect();
            handles.into_iter().map(|h| h.join().unwrap_or_else(|_| Err("a run panicked".into()))).collect()
        });
        for (&(c, k), r) in chunk.iter().zip(finished) {
            let slot = if c == usize::MAX { 0 } else { c + 1 };
            runs[slot][k] = Some(r?);
        }
        if baseline.is_empty() && runs[0].iter().all(Option::is_some) {
            baseline = runs[0].iter().flatten().cloned().collect();
        }
        // report the cases done, in order
        while !baseline.is_empty() && reported < variants.len() && runs[reported + 1].iter().all(Option::is_some) {
            done(reported, &baseline, runs[reported + 1].iter().flatten().cloned().collect());
            reported += 1;
        }
    }
    Ok(baseline)
}

/// An improvement [`improve_line`] tries on an equipment type (parsed from
/// `tool`, `setups:F`, `repairs:F`, `failures:F`, `scrap:F`, `pm:F`; without
/// `:F` the factor is 0.5;
/// `split:N` or `split:N:H`, without them in 2; `merge:W` or `merge:W:H`,
/// without them 0.2 and 0; `cover` or `cover:G`, without it 0).
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub enum Lever {
    /// One tool more in each of the type's groups, in the bay of the
    /// group's last tool (the layout and the rails stay).
    Tool,
    /// Every setup time of the type (setup matrix and its steps' own) times
    /// the factor.
    Setups(f64),
    /// The type's mean repair time times the factor (above 0; its spread
    /// scales with it).
    Repairs(f64),
    /// The type's failure rate at every age times the factor (0: no
    /// failures). The mean time between failures grows by `F^(-1/k)`, k the
    /// Weibull shape (1 for exponential failures), and the shape stays. So F
    /// times the failures where they come at random or PMs keep renewing
    /// the tool; a tool that wears out and is only repaired gets old enough
    /// to fail all the same, `F^(1/k)` times as often.
    Failures(f64),
    /// The probability that a failure scraps the job
    /// (`EquipmentType::scrap_on_failure`) times the factor (0: none; at
    /// most a probability of 1).
    Scrap(f64),
    /// Every PM plan's duration (and its offset) times the factor (above 0).
    Pm(f64),
    /// Every PM in `parts` shorter ones, as often as the parts: the same PM
    /// time per hour or wafer, plus `extra_h` hours for each part (cooling
    /// down, requalifying). A `restoration` is shared out so that the parts
    /// in a row restore what the whole does. PMs that renew the tool
    /// (`as_good_as_new`, a restoration of 1), cover others (a part does not
    /// do all their work) or are due by drift stay whole,
    /// and a type with process drift has nothing to split: any of its PMs
    /// restarts the drift, so shorter ones would come free.
    Split {
        /// Parts each PM is done in, at least 2.
        parts: u32,
        /// Hours each part takes more.
        extra_h: f64,
    },
    /// The other way round: a tool's PMs done together
    /// (`EquipmentType::pm_merge`). When one starts, the type's other plans
    /// that are due, or no longer than it and within `window` of their
    /// interval of falling due, join it, each `saved_h` hours shorter than alone. For types with at least two
    /// PM plans; it replaces a merge the spec has.
    Merge {
        /// Share of its interval a PM may be done early, from 0 to below 1.
        window: f64,
        /// Hours each PM that joins another saves.
        saved_h: f64,
    },
    /// Every PM includes the work of the type's shorter ones
    /// (`Maintenance::covers`, by `duration_h`): they start their interval
    /// again with it. What a plan covers already stays. For types with PMs
    /// of different lengths; plans due by drift are left out.
    Cover {
        /// Share of its interval a covered PM may run over to wait for one
        /// that covers it (`Maintenance::grace`), from 0 to below 1; 0
        /// leaves the plans' own.
        grace: f64,
    },
    /// The type's tools with a model of their own (`EquipmentType::tools`)
    /// fail, are repaired and maintained like its others: what it is worth to
    /// find and mend what makes a tool fail more often. For types with such
    /// tools.
    Alike,
}

impl Lever {
    /// The lever's name (`tool`, `setups:F`).
    #[must_use]
    pub fn name(self) -> String {
        match self {
            Lever::Tool => "tool".into(),
            Lever::Setups(f) => format!("setups:{f}"),
            Lever::Repairs(f) => format!("repairs:{f}"),
            Lever::Failures(f) => format!("failures:{f}"),
            Lever::Scrap(f) => format!("scrap:{f}"),
            Lever::Pm(f) => format!("pm:{f}"),
            Lever::Split { parts, extra_h: 0.0 } => format!("split:{parts}"),
            Lever::Split { parts, extra_h } => format!("split:{parts}:{extra_h}"),
            Lever::Merge { window, saved_h } => format!("merge:{window}:{saved_h}"),
            Lever::Cover { grace: 0.0 } => "cover".into(),
            Lever::Cover { grace } => format!("cover:{grace}"),
            Lever::Alike => "alike".into(),
        }
    }

    /// The lever's name without its factor.
    #[must_use]
    pub fn kind(self) -> &'static str {
        match self {
            Lever::Tool => "tool",
            Lever::Setups(_) => "setups",
            Lever::Repairs(_) => "repairs",
            Lever::Failures(_) => "failures",
            Lever::Scrap(_) => "scrap",
            Lever::Pm(_) => "pm",
            Lever::Split { .. } => "split",
            Lever::Merge { .. } => "merge",
            Lever::Cover { .. } => "cover",
            Lever::Alike => "alike",
        }
    }

    /// Whether both change the same thing by a factor (or split it): on one
    /// type, one of them is a deeper cut than the other.
    fn same_kind(self, other: Self) -> bool {
        self != Lever::Tool && std::mem::discriminant(&self) == std::mem::discriminant(&other)
    }

    /// Whether it is a deeper cut than `held`, of the same kind (two merges
    /// or coverings have no order: any other one may take the place of the
    /// one held).
    fn deeper_than(self, held: Self) -> bool {
        matches!(self, Lever::Merge { .. } | Lever::Cover { .. }) || self.factor() < held.factor()
    }

    /// The factor on times, a split's on each PM (a tool more, a merge and
    /// covering have none).
    fn factor(self) -> Option<f64> {
        match self {
            Lever::Tool | Lever::Merge { .. } | Lever::Cover { .. } | Lever::Alike => None,
            Lever::Setups(f) | Lever::Repairs(f) | Lever::Failures(f) | Lever::Scrap(f) | Lever::Pm(f) => Some(f),
            Lever::Split { parts, .. } => Some(1.0 / f64::from(parts)),
        }
    }

    /// `eq` with the lever pulled on its own fields; `None` when it has
    /// nothing the lever changes (a tool more and the steps' setup times
    /// are not the type's fields: [`improve_line`] handles them).
    fn scale(self, eq: &EquipmentType) -> Option<EquipmentType> {
        if self == Lever::Alike {
            return (!eq.tools.is_empty()).then(|| eq.of_tool(""));
        }
        on_models(eq, |e| self.scale_of(e))
    }

    /// [`Lever::scale`] on one model.
    fn scale_of(self, eq: &EquipmentType) -> Option<EquipmentType> {
        let mut out = eq.clone();
        let fails = matches!((eq.mtbf_h, eq.mttr_h), (Some(a), Some(b)) if a != 0.0 && b != 0.0);
        match self {
            Lever::Tool | Lever::Alike => return Some(out),
            Lever::Setups(f) => {
                for c in &mut out.setup_changes {
                    c.setup_min *= f;
                }
            }
            Lever::Repairs(f) => {
                if !fails {
                    return None;
                }
                out.scale_repairs(f);
            }
            Lever::Failures(f) => {
                if !fails {
                    return None;
                }
                let k = if eq.failure_dist == FailureDist::Weibull { eq.weibull_shape } else { 1.0 };
                out.mtbf_h = eq.mtbf_h.filter(|_| f > 0.0).map(|h| h * math::pow(f, -1.0 / k));
            }
            Lever::Scrap(f) => {
                if !fails || eq.scrap_on_failure <= 0.0 {
                    return None;
                }
                out.scrap_on_failure = (eq.scrap_on_failure * f).min(1.0);
            }
            Lever::Pm(f) => {
                if eq.pm.is_empty() {
                    return None;
                }
                for m in &mut out.pm {
                    m.duration_h *= f;
                    m.duration_offset_h *= f;
                }
            }
            Lever::Split { parts, extra_h } => {
                if eq.drift.is_some() {
                    return None;
                }
                let mut any = false;
                let whole = |m: &Maintenance| m.at_drift.is_some() || m.restored_share() >= 1.0 || !m.covers.is_empty();
                for m in out.pm.iter_mut().filter(|m| !whole(m)) {
                    let mut share = 1.0 / f64::from(parts);
                    if let Some(w) = m.every_wafers {
                        // a counter in whole wafers: the part takes its share of it
                        let part = (f64::from(w) * share).round().max(1.0);
                        share = part / f64::from(w);
                        m.every_wafers = Some(part as u32);
                    }
                    m.every_h = m.every_h.map(|h| h * share);
                    m.first_h = m.first_h.map(|h| h * share);
                    m.duration_h = m.duration_h * share + extra_h;
                    m.duration_offset_h *= share;
                    m.restoration = m.restoration.map(|r| 1.0 - math::pow(1.0 - r, share));
                    any = true;
                }
                if !any {
                    return None;
                }
            }
            Lever::Merge { window, saved_h } => {
                if eq.pm.len() < 2 {
                    return None;
                }
                out.pm_merge = Some(PmMerge::new(window, saved_h));
            }
            Lever::Cover { grace } => {
                for (i, m) in eq.pm.iter().enumerate().filter(|(_, m)| m.at_drift.is_none()) {
                    let covered = eq.covered_pms(i);
                    for (k, shorter) in eq.pm.iter().enumerate() {
                        // not one that covers it, else they would go round
                        let new = shorter.duration_h < m.duration_h
                            && shorter.at_drift.is_none()
                            && !covered.contains(&k)
                            && !eq.covered_pms(k).contains(&i);
                        if new && !out.pm[i].covers.contains(&shorter.name) {
                            out.pm[i].covers.push(shorter.name.clone());
                        }
                    }
                }
                if grace > 0.0 {
                    let covered: Vec<usize> = (0..out.pm.len()).flat_map(|i| out.covered_pms(i)).collect();
                    for k in covered {
                        out.pm[k].grace = grace;
                    }
                }
                if out == *eq || (0..out.pm.len()).any(|i| out.covered_pms(i).contains(&i)) {
                    return None;
                }
            }
        }
        Some(out)
    }
}

impl std::str::FromStr for Lever {
    type Err = String;

    /// `tool`, `setups`, `repairs`, `failures`, `scrap`, `pm` with `:F`
    /// (without: times 0.5), or
    /// `split` with `:N` and `:N:H` (without: in 2, no hours more), or
    /// `merge` with `:W` and `:W:H` (without: a window of 0.2, no hours saved),
    /// or `cover` with `:G` (without: no plan waits), or `alike`.
    fn from_str(s: &str) -> Result<Self, String> {
        if s == "tool" {
            return Ok(Lever::Tool);
        }
        if s == "cover" {
            return Ok(Lever::Cover { grace: 0.0 });
        }
        if s == "alike" {
            return Ok(Lever::Alike);
        }
        if let Some(g) = s.strip_prefix("cover:") {
            let grace = g.parse::<f64>().map_err(|e| format!("{s}: {e}"))?;
            if !(0.0..1.0).contains(&grace) {
                return Err(format!("{s}: cover or cover:G, G from 0 to below 1"));
            }
            return Ok(Lever::Cover { grace });
        }
        if s == "split" || s.starts_with("split:") {
            let mut fields = s.split(':').skip(1);
            let parts = fields.next().map_or(Ok(2), |n| n.parse::<u32>().map_err(|e| format!("{s}: {e}")))?;
            let extra_h = fields.next().map_or(Ok(0.0), |h| h.parse::<f64>().map_err(|e| format!("{s}: {e}")))?;
            if fields.next().is_some() || parts < 2 || !extra_h.is_finite() || extra_h < 0.0 {
                return Err(format!("{s}: split:N or split:N:H, N at least 2, H hours at least 0"));
            }
            return Ok(Lever::Split { parts, extra_h });
        }
        if s == "merge" || s.starts_with("merge:") {
            let number = |x: Option<&str>, without: f64| {
                x.map_or(Ok(without), |x| x.parse::<f64>().map_err(|e| format!("{s}: {e}")))
            };
            let mut fields = s.split(':').skip(1);
            let (window, saved_h) = (number(fields.next(), 0.2)?, number(fields.next(), 0.0)?);
            if fields.next().is_some() || !(0.0..1.0).contains(&window) || !saved_h.is_finite() || saved_h < 0.0 {
                return Err(format!("{s}: merge:W or merge:W:H, W from 0 to below 1, H hours at least 0"));
            }
            return Ok(Lever::Merge { window, saved_h });
        }
        let (name, f) = match s.split_once(':') {
            Some((name, f)) => (name, f.parse::<f64>().map_err(|e| format!("{s}: {e}"))?),
            None => (s, 0.5),
        };
        let lever = match name {
            "setups" => Lever::Setups(f),
            "repairs" => Lever::Repairs(f),
            "failures" => Lever::Failures(f),
            "scrap" => Lever::Scrap(f),
            "pm" => Lever::Pm(f),
            _ => {
                return Err(format!(
                    "{s:?} is not tool, setups, repairs, failures, scrap or pm (with :F), split (:N:H), \
                     merge (:W:H), cover (:G) or alike"
                ));
            }
        };
        let may_be_0 = matches!(name, "setups" | "failures" | "scrap");
        if !f.is_finite() || f < 0.0 || (f == 0.0 && !may_be_0) {
            let least = if may_be_0 { "at least 0" } else { "above 0" };
            return Err(format!("{s}: the factor must be finite and {least}"));
        }
        Ok(lever)
    }
}

/// What [`improve_line`] tries, and on how many seeds.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct ImproveOptions {
    /// Equipment types (empty: every type in the line the lever applies to).
    pub types: Vec<String>,
    /// Levers (empty: a tool more, and setups, repairs and PMs halved).
    pub levers: Vec<Lever>,
    /// Seeds per case (`Options::seed` and the next ones, paired).
    pub seeds: u32,
    /// Combinations: levers pulled together, each part (type, lever) also
    /// alone. Given without types and levers, only the parts run alone.
    pub combos: Vec<Vec<(String, Lever)>>,
    /// Greedy build: at most this many levers kept (0: none). The levers
    /// that gain clearly alone are pulled on top of each other, most gain
    /// first; each stays only while it clearly adds to the set so far.
    /// Several factors of one lever (`pm:0.75`, `pm:0.5`, `pm:0.25`) are
    /// depths of the same cut: on one type the set holds one of them, and a
    /// deeper one takes the place of the one before
    /// ([`GreedyStep::replaces`]).
    pub greedy: usize,
    /// What pulling a lever costs, by `LEVER` or `TYPE=LEVER` (LEVER as
    /// `tool`, `setups`, or with its factor, `setups:0.5`; the most
    /// specific key wins). Given, the greedy build tries the levers by
    /// cycle time saved per cost (cost 0 first), and every lever tried
    /// needs a cost. A deeper cut costs its own cost instead of the
    /// shallower one's, so it is tried by what it saves more per cost more.
    pub costs: BTreeMap<String, f64>,
    /// Most the greedy build may spend (needs `costs` and `greedy`): a
    /// lever that would spend more is skipped, cheaper ones still tried.
    pub budget: Option<f64>,
    /// After the greedy build, search the release-control limit on the line
    /// as given and on it with the set ([`TunedSet`]); `seeds` replaces the
    /// tuning's seeds (no adaptive seeds), and the set's limit must ship
    /// on each seed what the line as given ships without control, less
    /// `max_loss` of its mean (paired), so the gain goes to lead time.
    pub tune: Option<Tuning>,
    /// Levers pulled on the line before anything else (type, lever): the
    /// line "as given" is then the spec's with these, and every gain,
    /// combination, build and tuning is measured on it.
    pub base: Vec<(String, Lever)>,
    /// What the gains are ranked and the greedy build kept by (default
    /// cycle time saved).
    pub objective: Objective,
    /// Runs the greedy set once more on this many seeds after `seeds`
    /// ([`Improvement::confirmed`]; 0: not, else at least 2): a lever that
    /// only just passed on the seeds it was chosen on may add nothing.
    pub confirm_seeds: u32,
    /// Builds a greedy set for each of these budgets too
    /// ([`Improvement::curve`]; needs costs): what more money buys.
    pub budgets: Vec<f64>,
    /// Builds the budgets' sets again with the costs of one kind of lever
    /// (tools, setups, repairs, PMs, splits, merges, covering) times each of these, one kind at a
    /// time ([`Improvement::prices`]; needs budgets): which choices hang on
    /// the prices.
    pub price_factors: Vec<f64>,
    /// Refines the greedy set ([`Improvement::refined`]; needs `greedy`): at
    /// most this many changes (0: none). The build never takes a lever back,
    /// though a later one may have made it needless, nor sees what two
    /// levers do in place of a dearer one.
    pub refine: usize,
    /// Checks a change that takes a lever out, or cuts it less deep, on this
    /// many seeds before the refining makes it ([`RefineStep::checked`]; 0:
    /// on `seeds` alone, else more than those; needs `refine`): a loss too
    /// small to show on `seeds` may show on more. The seeds added lie after
    /// the `confirm_seeds`, so those stay unseen.
    pub refine_seeds: u32,
    /// While the greedy build cannot tell whether a lever adds to the set, it
    /// runs both on `seeds` more seeds, up to this many (0, or at most
    /// `seeds`: none; needs `greedy`); one still unclear then is left. By
    /// [`Objective::ShippedFirst`] it then also tries the levers that clearly
    /// save hours alone and lose lots in the mean, but not clearly. The
    /// confirming seeds come after these. With `refine` it needs at least as
    /// many `refine_seeds`: fewer would take out what more have kept.
    pub max_seeds: u32,
    /// Before each lever after the first one kept, the greedy build runs this
    /// many of those next in line on top of the set and tries the one that
    /// adds most there, per cost with `costs` (0 or 1: it goes by what they
    /// gain alone, as without; needs `greedy`). Levers on one bottleneck
    /// overlap, so one that is good alone may add little to a set that has
    /// another. What a lever added where it was last run is its place in the
    /// line from then on; the others keep what they gain alone.
    pub rerank: usize,
    /// Builds the set again for each of these worths of an hour in lots (as
    /// [`Objective::Worth`], whatever `objective` is; within `budget`; needs
    /// `greedy`): [`Improvement::worths`]. A set tried for one of them does
    /// not run again for another, and each gets the best for it of all sets
    /// kept on the way.
    pub worths: Vec<f64>,
    /// The hours of `worths` are lead time ([`Objective::WorthLead`]).
    pub worths_lead: bool,
}

/// What [`improve_line`] ranks gains and builds its set by, and
/// [`crate::tune_pm`] keeps a change for.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
#[non_exhaustive]
pub enum Objective {
    /// Mean cycle time saved.
    #[default]
    CycleTime,
    /// Lots shipped more: on a line loaded past what it ships (say with
    /// `Options::release_factor`), the capacity a lever adds; with scrap, the
    /// lots not lost.
    Shipped,
    /// Lots shipped where their difference is clear, the cycle time where it
    /// is not (and the mean loses no lots). Needs seeds to tell: at least two
    /// a trial. [`improve_line`] ranks the levers with clearly more lots
    /// first, by lots, then the others by hours; with costs its greedy build
    /// tries them by hours per cost, and the lots only decide what it keeps.
    ShippedFirst,
    /// Both in one figure: lots shipped plus the hours of mean cycle time
    /// saved times this many lots (what an hour is worth, above 0). Its
    /// interval is that of the figure, seed by seed.
    Worth(f64),
    /// The same with the hours of mean lead time (planned release to ship)
    /// saved: where an earlier delivery is worth something, not less time in
    /// the line. The two differ only under release control, which holds lots
    /// back before the line.
    WorthLead(f64),
}

/// A paired difference: the mean and its 95 % half-width.
type Diff = (f64, Option<f64>);

/// How much better one line is than another.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Merit {
    /// What `value` counts, best first: 1 lots clearly gained, 0 hours
    /// saved, -1 lots clearly lost. Always 0 for the objectives with one unit.
    class: i8,
    value: f64,
    /// The mean is better.
    ahead: bool,
    /// Better beyond the 95 % interval.
    clear: bool,
}

impl Merit {
    /// Neither better nor worse: nothing to compare.
    const NONE: Self = Self { class: 0, value: 0.0, ahead: false, clear: false };

    fn one_unit(d: Option<Diff>) -> Self {
        d.map_or(Self::NONE, |d| Self { class: 0, value: d.0, ahead: d.0 > 0.0, clear: clearly_positive(Some(d)) })
    }
}

/// Orders by class, then value.
fn by_merit(a: (i8, f64), b: (i8, f64)) -> std::cmp::Ordering {
    a.0.cmp(&b.0).then(a.1.total_cmp(&b.1))
}

impl Objective {
    /// `cycle-time`, `shipped`, `shipped-first`, `worth` or `worth-lead`
    /// (without its lots an hour).
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::CycleTime => "cycle-time",
            Self::Shipped => "shipped",
            Self::ShippedFirst => "shipped-first",
            Self::Worth(_) => "worth",
            Self::WorthLead(_) => "worth-lead",
        }
    }

    /// An hour of cycle time (`lead`: of lead time) worth `lots`.
    pub(crate) fn of_worth(lots: f64, lead: bool) -> Self {
        if lead { Self::WorthLead(lots) } else { Self::Worth(lots) }
    }

    /// The hours of a run it counts.
    pub(crate) fn hours(self, r: &Run) -> Option<f64> {
        if matches!(self, Self::WorthLead(_)) { r.lead_time_h } else { r.cycle_time_h }
    }

    /// Refuses an hour that is not worth a positive number of lots.
    pub(crate) fn check(self) -> Result<(), String> {
        match self {
            Self::Worth(w) | Self::WorthLead(w) if !(w.is_finite() && w > 0.0) => {
                Err(format!("an hour must be worth a positive number of lots, not {w}"))
            }
            _ => Ok(()),
        }
    }

    /// What `with` is worth more than `than`, in lots (paired by seed;
    /// `None` for the other objectives).
    pub(crate) fn worth(self, with: &[Run], than: &[Run]) -> Option<Diff> {
        let (Self::Worth(_) | Self::WorthLead(_)) = self else { return None };
        paired_difference(with, than, |r| figure(self, r))
    }

    /// The merit of `lots` shipped more, `hours` of cycle time saved and
    /// their `worth` together.
    fn judge(self, lots: Option<Diff>, hours: Option<Diff>, worth: Option<Diff>) -> Merit {
        match (self, lots) {
            (Self::CycleTime, _) => Merit::one_unit(hours),
            (Self::Worth(_) | Self::WorthLead(_), _) => Merit::one_unit(worth),
            (Self::Shipped, _) => Merit::one_unit(lots),
            (Self::ShippedFirst, None) => Merit::NONE,
            (Self::ShippedFirst, Some(lots)) => {
                let longer = hours.map(|(h, hw)| (-h, hw));
                let clear = shipped_first(lots, longer, 0.0, 0.0) == Some(true);
                if clear_of(lots.0, lots.1, 0.0) {
                    return Merit { class: if lots.0 > 0.0 { 1 } else { -1 }, value: lots.0, ahead: clear, clear };
                }
                let value = hours.map_or(0.0, |h| h.0);
                Merit { class: 0, value, ahead: lots.0 >= 0.0 && value > 0.0, clear }
            }
        }
    }

    /// Whether more seeds are not needed to tell if a step adds.
    fn decided(self, step: &GreedyStep) -> bool {
        let lots = (step.added_shipped, step.added_shipped_ci95);
        let hours = step.added_h.map(|h| (h, step.added_ci95));
        match self {
            Self::CycleTime => hours.is_none_or(|(h, hw)| clear_of(h, hw, 0.0)),
            Self::Shipped => clear_of(lots.0, lots.1, 0.0),
            Self::Worth(_) | Self::WorthLead(_) => {
                step.added_worth.is_none_or(|w| clear_of(w, step.added_worth_ci95, 0.0))
            }
            Self::ShippedFirst => shipped_first(lots, hours.map(|(h, hw)| (-h, hw)), 0.0, 0.0).is_some(),
        }
    }

    /// How much better `with` is than `than` (paired by seed).
    fn better(self, with: &[Run], than: &[Run]) -> Merit {
        let lots = paired_difference(than, with, |r| Some(r.shipped as f64));
        self.judge(lots, paired_difference(with, than, |r| r.cycle_time_h), self.worth(with, than))
    }

    /// The same in the unit of a merit's `class`.
    fn in_unit(self, class: i8, with: &[Run], than: &[Run]) -> f64 {
        let unit = match (self, class) {
            (Self::ShippedFirst, 0) => Self::CycleTime,
            (Self::ShippedFirst, _) => Self::Shipped,
            (one, _) => one,
        };
        unit.better(with, than).value
    }

    /// A gain's merit.
    fn of(self, g: &Gain) -> Merit {
        let hours = g.cycle_time_h.map(|m| (m, g.cycle_time_ci95));
        self.judge(Some((g.shipped, g.shipped_ci95)), hours, g.worth.map(|w| (w, g.worth_ci95)))
    }

    /// What `g` gains more than `held` does, each alone.
    fn of_more(self, g: &Gain, held: &Gain) -> Merit {
        if self == Self::ShippedFirst {
            return self.better(&g.runs, &held.runs);
        }
        let value = self.of(g).value - self.of(held).value;
        Merit { value, ahead: value > 0.0, ..Merit::NONE }
    }
}

impl std::str::FromStr for Objective {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, String> {
        match s {
            "cycle-time" | "cycle_time" => Ok(Self::CycleTime),
            "shipped" => Ok(Self::Shipped),
            "shipped-first" | "shipped_first" => Ok(Self::ShippedFirst),
            other => {
                let of = |kind: &str, lead| {
                    let lots = other.strip_prefix(kind)?.parse().ok()?;
                    Some(Self::of_worth(lots, lead))
                };
                let worth = of("worth:", false).or_else(|| of("worth-lead:", true)).ok_or_else(|| {
                    format!(
                        "{other:?} is not cycle-time, shipped, shipped-first, worth:LOTS_AN_HOUR or \
                         worth-lead:LOTS_AN_HOUR"
                    )
                })?;
                worth.check().map(|()| worth)
            }
        }
    }
}

impl Default for ImproveOptions {
    fn default() -> Self {
        Self {
            types: Vec::new(),
            levers: Vec::new(),
            seeds: 3,
            combos: Vec::new(),
            greedy: 0,
            costs: BTreeMap::new(),
            budget: None,
            tune: None,
            base: Vec::new(),
            objective: Objective::CycleTime,
            confirm_seeds: 0,
            budgets: Vec::new(),
            price_factors: Vec::new(),
            refine: 0,
            refine_seeds: 0,
            max_seeds: 0,
            rerank: 0,
            worths: Vec::new(),
            worths_lead: false,
        }
    }
}

impl ImproveOptions {
    /// Returns the value after `f` changed it (the type is `#[non_exhaustive]`).
    #[must_use]
    pub fn with(mut self, f: impl FnOnce(&mut Self)) -> Self {
        f(&mut self);
        self
    }

    /// The most seeds a set of the greedy build may get.
    fn most_seeds(&self) -> u32 {
        self.seeds.max(self.max_seeds)
    }

    /// Whether the greedy build tries a lever with this gain alone.
    fn tries(&self, g: &Gain) -> bool {
        self.objective.of(g).clear
            || self.objective == Objective::ShippedFirst
                && self.max_seeds > self.seeds
                && clearly_positive(g.cycle_time_h.map(|h| (h, g.cycle_time_ci95)))
                && !(g.shipped < 0.0 && clear_of(g.shipped, g.shipped_ci95, 0.0))
    }
}

/// What one lever on one type gains.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct Gain {
    /// The equipment type.
    pub type_id: String,
    /// The lever.
    pub lever: Lever,
    /// Tools of the type in the line as given.
    pub tools: usize,
    /// Mean cycle time as given minus with the lever, hours (paired by seed).
    pub cycle_time_h: Option<f64>,
    /// Half-width of its 95 % interval (Student's t over the seeds).
    pub cycle_time_ci95: Option<f64>,
    /// Lots shipped with the lever minus as given (mean over the seeds).
    pub shipped: f64,
    /// Half-width of its 95 % interval.
    pub shipped_ci95: Option<f64>,
    /// Lots shipped more plus the hours saved, each at its worth in lots
    /// (paired; only with [`Objective::Worth`]).
    pub worth: Option<f64>,
    /// Half-width of its 95 % interval.
    pub worth_ci95: Option<f64>,
    /// The runs with the lever, by seed.
    pub runs: Vec<Run>,
}

/// What [`improve_line`] found.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct Improvement {
    /// The runs as given, by seed.
    pub baseline: Vec<Run>,
    /// Every lever on every type, most cycle time gained first (the
    /// combinations' parts among them).
    pub gains: Vec<Gain>,
    /// The combinations, in the order given.
    pub combos: Vec<Combo>,
    /// The greedy build's steps, in the order tried ([`ImproveOptions::greedy`]).
    pub greedy: Vec<GreedyStep>,
    /// The greedy set on later seeds ([`ImproveOptions::confirm_seeds`];
    /// `None` too when the build kept nothing).
    pub confirmed: Option<ConfirmedSet>,
    /// The greedy set refined ([`ImproveOptions::refine`]; `None` too when
    /// the build kept nothing).
    pub refined: Option<Refined>,
    /// The set each of [`ImproveOptions::budgets`] buys, cheapest first.
    pub curve: Vec<BudgetPoint>,
    /// The set for each of [`ImproveOptions::worths`], the least worth first.
    pub worths: Vec<WorthPoint>,
    /// The curve with other prices ([`ImproveOptions::price_factors`]).
    pub prices: Vec<PriceCase>,
    /// The release-control limit searched with and without the set
    /// ([`ImproveOptions::tune`]).
    pub tuned: Option<TunedSet>,
}

/// The greedy set after taking levers back and trading them
/// ([`ImproveOptions::refine`]).
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct Refined {
    /// Every change tried, in order.
    pub steps: Vec<RefineStep>,
    /// The set it ends with, in the order pulled.
    pub set: Vec<(String, Lever)>,
    /// What it costs (0 without costs).
    pub cost: f64,
    /// What it gains on the build's seeds; `more`: against the greedy set.
    pub gain: SetGain,
    /// The same on the [`ImproveOptions::confirm_seeds`] later ones, which
    /// no change was chosen on (`None` too when nothing changed).
    pub confirmed: Option<SetGain>,
}

/// One change to the set tried in [`Refined`].
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct RefineStep {
    /// The lever taken out.
    pub removed: Option<(String, Lever)>,
    /// The lever put in.
    pub added: Option<(String, Lever)>,
    /// Whether the set was changed so.
    pub taken: bool,
    /// What the changed set costs (0 without costs).
    pub cost: f64,
    /// What the changed set gains; `more`: against the set before the change.
    pub gain: SetGain,
    /// The same on all the [`ImproveOptions::refine_seeds`] (`None`: not
    /// checked, as it was no saver, or already out on the build's seeds).
    pub checked: Option<SetGain>,
}

/// The budgets' sets with one kind of lever dearer or cheaper.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct PriceCase {
    /// The kind whose costs change: `tool`, `setups`, `repairs`, `pm` or `split`.
    pub kind: String,
    /// What they are multiplied by.
    pub factor: f64,
    /// The set each budget buys at these prices, on the build's seeds only
    /// (`confirmed` is `None`).
    pub curve: Vec<BudgetPoint>,
}

/// How often a lever is bought as the prices change
/// ([`Improvement::price_shares`]).
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct PriceShare {
    /// The equipment type.
    pub type_id: String,
    /// The lever's kind, at any depth.
    pub kind: String,
    /// The prices, as given and changed, under which the set holds it.
    pub cases: usize,
    /// Those by lever: its depths, most often first.
    pub levers: Vec<(Lever, usize)>,
}

/// What a budget buys: of the sets the greedy builds kept on their way,
/// under any of the budgets and prices, the one that gains most for it.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct BudgetPoint {
    /// The budget.
    pub budget: f64,
    /// The levers bought, in the order pulled.
    pub set: Vec<(String, Lever)>,
    /// What they cost together.
    pub cost: f64,
    /// Whether it is where the greedy build under this budget ended (else
    /// that one gains less: it spent on a lever that led nowhere better).
    pub own_build: bool,
    /// What they gain on the build's seeds.
    pub gain: SetGain,
    /// What they gain on [`ImproveOptions::confirm_seeds`] later ones: the
    /// levers were not chosen on these.
    pub confirmed: Option<SetGain>,
}

/// The set for one worth of an hour: of the sets the greedy builds kept on
/// their way, for any of the worths, the one worth most.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct WorthPoint {
    /// Lots an hour of mean cycle time is worth.
    pub worth: f64,
    /// The levers, in the order pulled.
    pub set: Vec<(String, Lever)>,
    /// What they cost together (0 without costs).
    pub cost: f64,
    /// Whether it is where the greedy build for this worth ended.
    pub own_build: bool,
    /// What they gain on the build's seeds; `more`: against the set of the
    /// worth before (first: as given).
    pub gain: SetGain,
    /// That in lots, an hour at its worth: the mean and its 95 % half-width.
    pub value: Option<(f64, Option<f64>)>,
    /// The gain on [`ImproveOptions::confirm_seeds`] later seeds.
    pub confirmed: Option<SetGain>,
    /// That in lots.
    pub confirmed_value: Option<(f64, Option<f64>)>,
}

/// What a set gains against the line as given and the one before (the budget's
/// or the worth's).
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct SetGain {
    /// Mean cycle time as given minus with the set, hours (paired by seed).
    pub cycle_time_h: Option<f64>,
    /// Half-width of its 95 % interval.
    pub cycle_time_ci95: Option<f64>,
    /// The same of the mean lead time (planned release to ship); differs only
    /// under release control.
    pub lead_time_h: Option<f64>,
    /// Half-width of its 95 % interval.
    pub lead_time_ci95: Option<f64>,
    /// Lots shipped with the set minus as given.
    pub shipped: f64,
    /// Half-width of its 95 % interval.
    pub shipped_ci95: Option<f64>,
    /// Mean cycle time with the set of the budget before (first budget: as
    /// given) minus with this one, hours (paired).
    pub more_h: Option<f64>,
    /// Half-width of its 95 % interval.
    pub more_ci95: Option<f64>,
    /// The same of the mean lead time.
    pub more_lead_h: Option<f64>,
    /// Half-width of its 95 % interval.
    pub more_lead_ci95: Option<f64>,
    /// Lots shipped with this set minus with the one before.
    pub more_shipped: f64,
    /// Half-width of its 95 % interval.
    pub more_shipped_ci95: Option<f64>,
    /// The worth of an hour, in lots, at which this set and the one before are
    /// level: the lots one ships more over the hours the other saves more (of
    /// lead time for [`Objective::WorthLead`]). `None` when one has both, or
    /// they are the same.
    pub level: Option<f64>,
    /// 95 % interval of [`SetGain::level`] (Fieller, paired by seed): the
    /// worths of an hour at which neither set is clearly the better one. From
    /// 0 when the lots do not tell them apart, without an upper end when the
    /// hours do not. `None` without a level or with fewer than two seeds.
    pub level_ci95: Option<(f64, Option<f64>)>,
    /// The runs with the set, by seed.
    pub runs: Vec<Run>,
}

impl SetGain {
    /// Whether the level is bounded on both sides: one set clearly ships more
    /// and the other clearly saves more hours.
    #[must_use]
    pub fn level_settled(&self) -> bool {
        matches!(self.level_ci95, Some((low, Some(_))) if low > 0.0)
    }

    fn new(baseline: &[Run], before: &[Run], runs: Vec<Run>) -> Self {
        Self::of(Objective::CycleTime, baseline, before, runs)
    }

    /// The gain, its level in the hours `objective` counts.
    pub(crate) fn of(objective: Objective, baseline: &[Run], before: &[Run], runs: Vec<Run>) -> Self {
        let lead = paired_difference(&runs, baseline, |r| r.lead_time_h);
        let more_lead = paired_difference(&runs, before, |r| r.lead_time_h);
        let more_hours = paired_difference(&runs, before, |r| objective.hours(r)).map_or(0.0, |c| c.0);
        let ct = paired_difference(&runs, baseline, |r| r.cycle_time_h);
        let sh = paired_difference(baseline, &runs, |r| Some(r.shipped as f64));
        let more = paired_difference(&runs, before, |r| r.cycle_time_h);
        let more_lots = paired_difference(before, &runs, |r| Some(r.shipped as f64));
        let trades: Vec<(f64, f64)> = (runs.iter().zip(before))
            .filter_map(|(r, b)| Some((objective.hours(b)? - objective.hours(r)?, r.shipped as f64 - b.shipped as f64)))
            .collect();
        Self {
            cycle_time_h: ct.map(|c| c.0),
            cycle_time_ci95: ct.and_then(|c| c.1),
            lead_time_h: lead.map(|c| c.0),
            lead_time_ci95: lead.and_then(|c| c.1),
            shipped: sh.map_or(0.0, |c| c.0),
            shipped_ci95: sh.and_then(|c| c.1),
            more_h: more.map(|c| c.0),
            more_ci95: more.and_then(|c| c.1),
            more_lead_h: more_lead.map(|c| c.0),
            more_lead_ci95: more_lead.and_then(|c| c.1),
            more_shipped: more_lots.map_or(0.0, |c| c.0),
            more_shipped_ci95: more_lots.and_then(|c| c.1),
            level: more_lots.filter(|(lots, _)| more_hours * lots < 0.0).map(|(lots, _)| -lots / more_hours),
            level_ci95: level_interval(&trades),
            runs,
        }
    }
}

/// The 95 % interval of the worth x at which `lots + x hours` is 0 on the mean
/// of the pairs (hours, lots), within x > 0 (Fieller): the x whose own paired
/// interval holds 0, i.e. `a x^2 + 2 b x + c <= 0`. Its lower end is 0 when
/// the lots alone hold 0, its upper end open when the hours do.
fn level_interval(pairs: &[(f64, f64)]) -> Option<(f64, Option<f64>)> {
    let n = pairs.len() as f64;
    if pairs.len() < 2 {
        return None;
    }
    let (h, s) = (pairs.iter().map(|p| p.0).sum::<f64>() / n, pairs.iter().map(|p| p.1).sum::<f64>() / n);
    if h * s >= 0.0 {
        return None;
    }
    let t = t95(pairs.len() - 1);
    let q = t * t / (n * (n - 1.0));
    let spread = |f: &dyn Fn(f64, f64) -> f64| q * pairs.iter().map(|p| f(p.0 - h, p.1 - s)).sum::<f64>();
    let a = h * h - spread(&|dh, _| dh * dh);
    let b = h * s - spread(&|dh, ds| dh * ds);
    let c = s * s - spread(&|_, ds| ds * ds);
    let root = (b * b - a * c).max(0.0).sqrt();
    // the level itself lies inside, whatever the rounding
    let level = -s / h;
    let low = if c > 0.0 { (c / (root - b)).min(level) } else { 0.0 };
    let high = (a > 0.0).then(|| ((root - b) / a).max(level));
    Some((low, high))
}

/// The greedy set on seeds the build did not see.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct ConfirmedSet {
    /// The line as given on these seeds.
    pub baseline: Vec<Run>,
    /// The kept levers in the order pulled, each on top of all before it;
    /// `kept`: it clearly adds here too. One that does not may still help:
    /// its interval holds 0.
    pub steps: Vec<GreedyStep>,
    /// The set of the confirmed levers alone on the same seeds; `None` when
    /// that is all of them or none.
    pub trimmed: Option<TrimmedSet>,
}

impl ConfirmedSet {
    /// The levers that clearly add on these seeds too, in order (of a
    /// lever's depths the deepest that does).
    #[must_use]
    pub fn set(&self) -> Vec<(String, Lever)> {
        parts_of(&set_of(&self.steps))
    }

    /// What they cost together (0 without costs).
    #[must_use]
    pub fn cost(&self) -> f64 {
        cost_of_set(&set_of(&self.steps))
    }
}

/// A greedy set without the levers that were not confirmed.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct TrimmedSet {
    /// Mean cycle time as given minus with it, hours (paired by seed).
    pub cycle_time_h: Option<f64>,
    /// Half-width of its 95 % interval.
    pub cycle_time_ci95: Option<f64>,
    /// Lots shipped with it minus as given.
    pub shipped: f64,
    /// Half-width of its 95 % interval.
    pub shipped_ci95: Option<f64>,
    /// Mean cycle time with it minus with the whole set, hours: what
    /// dropping the others costs.
    pub lost_h: Option<f64>,
    /// Half-width of its 95 % interval.
    pub lost_ci95: Option<f64>,
    /// Lots shipped with the whole set minus with it.
    pub lost_shipped: f64,
    /// Half-width of its 95 % interval.
    pub lost_shipped_ci95: Option<f64>,
    /// The runs with it, by seed.
    pub runs: Vec<Run>,
}

/// The release-control limit on the line as given and with the greedy set.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct TunedSet {
    /// The search on the line as given.
    pub given: Tuned,
    /// The search with the greedy set's levers pulled, against the line as
    /// given's lots shipped without control.
    pub with_set: Tuned,
}

impl TunedSet {
    /// Mean lead time of the given line's best trial minus the set's best,
    /// hours, and the 95 % half-width (paired by seed).
    #[must_use]
    pub fn lead_time_saved(&self) -> Option<(f64, Option<f64>)> {
        paired_difference(&self.with_set.best.runs, &self.given.best.runs, |r| r.lead_time_h)
    }

    /// The same for the mean cycle time.
    #[must_use]
    pub fn cycle_time_saved(&self) -> Option<(f64, Option<f64>)> {
        paired_difference(&self.with_set.best.runs, &self.given.best.runs, |r| r.cycle_time_h)
    }
}

/// One lever tried in the greedy build.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct GreedyStep {
    /// The lever: (equipment type, lever).
    pub part: (String, Lever),
    /// Whether it stayed in the set (it clearly added to the set before it).
    pub kept: bool,
    /// The shallower cut on the same type it takes the place of (not pulled
    /// on top of it: its factor counts from the line as given).
    pub replaces: Option<Lever>,
    /// What it costs, in place of what `replaces` costs
    /// ([`ImproveOptions::costs`]; `None` without costs).
    pub cost: Option<f64>,
    /// Mean cycle time with the set before it minus with it too, hours (paired).
    pub added_h: Option<f64>,
    /// Half-width of its 95 % interval.
    pub added_ci95: Option<f64>,
    /// Lots shipped with it on top of the set before it minus without (paired).
    pub added_shipped: f64,
    /// Half-width of its 95 % interval.
    pub added_shipped_ci95: Option<f64>,
    /// What it adds in lots, hours at their worth (paired; only with
    /// [`Objective::Worth`]).
    pub added_worth: Option<f64>,
    /// Half-width of its 95 % interval.
    pub added_worth_ci95: Option<f64>,
    /// Mean cycle time as given minus with the set and this lever, hours.
    pub cycle_time_h: Option<f64>,
    /// Half-width of its 95 % interval.
    pub cycle_time_ci95: Option<f64>,
    /// Lots shipped with the set and this lever minus as given.
    pub shipped: f64,
    /// Half-width of its 95 % interval.
    pub shipped_ci95: Option<f64>,
    /// The runs with the set and this lever, by seed: as many as it took to
    /// tell ([`ImproveOptions::max_seeds`]), all of them compared.
    pub runs: Vec<Run>,
}

impl Improvement {
    /// The levers the greedy build kept, in order.
    #[must_use]
    pub fn greedy_set(&self) -> Vec<(String, Lever)> {
        parts_of(&set_of(&self.greedy))
    }

    /// For the budget at `i` of the curve, every lever some prices buy and
    /// under how many of them (as given and each of `prices`), most first.
    #[must_use]
    pub fn price_shares(&self, i: usize) -> Vec<PriceShare> {
        let mut shares: Vec<PriceShare> = Vec::new();
        let curves = std::iter::once(&self.curve).chain(self.prices.iter().map(|p| &p.curve));
        for (id, lever) in curves.filter_map(|c| c.get(i)).flat_map(|p| &p.set) {
            let at = shares.iter().position(|s| &s.type_id == id && s.kind == lever.kind()).unwrap_or_else(|| {
                let kind = lever.kind().to_string();
                shares.push(PriceShare { type_id: id.clone(), kind, cases: 0, levers: Vec::new() });
                shares.len() - 1
            });
            let share = &mut shares[at];
            share.cases += 1;
            match share.levers.iter_mut().find(|l| l.0 == *lever) {
                Some(l) => l.1 += 1,
                None => share.levers.push((*lever, 1)),
            }
        }
        for s in &mut shares {
            s.levers.sort_by_key(|l| std::cmp::Reverse(l.1));
        }
        shares.sort_by_key(|s| std::cmp::Reverse(s.cases));
        shares
    }

    /// What the greedy build's set costs (0 without costs).
    #[must_use]
    pub fn greedy_cost(&self) -> f64 {
        cost_of_set(&set_of(&self.greedy))
    }
}

/// The set the kept steps make: a deeper cut stands where the one it
/// replaces stood.
fn set_of(steps: &[GreedyStep]) -> Vec<&GreedyStep> {
    let mut set: Vec<&GreedyStep> = Vec::new();
    for g in steps.iter().filter(|g| g.kept) {
        match set.iter_mut().find(|x| x.part.0 == g.part.0 && x.part.1.same_kind(g.part.1)) {
            Some(x) => *x = g,
            None => set.push(g),
        }
    }
    set
}

fn parts_of(set: &[&GreedyStep]) -> Vec<(String, Lever)> {
    set.iter().map(|g| g.part.clone()).collect()
}

fn cost_of_set(set: &[&GreedyStep]) -> f64 {
    // an empty f64 sum is -0.0
    set.iter().filter_map(|g| g.cost).sum::<f64>() + 0.0
}

/// The order levers are pulled in: as given, but PMs are split last, so the
/// hours a split adds are not scaled by a cut given after it.
fn splits_last(levers: &[(String, Lever)]) -> impl Iterator<Item = &(String, Lever)> {
    let split = |l: &&(String, Lever)| matches!(l.1, Lever::Split { .. });
    levers.iter().filter(move |l| !split(l)).chain(levers.iter().filter(split))
}

/// `s` with each lever pulled in turn ([`splits_last`]).
fn pulled(s: &Setup, levers: &[(String, Lever)]) -> Variant {
    let mut v = Variant::new(s.fab.equipment.clone());
    for (id, lever) in splits_last(levers) {
        pull(s, &mut v, id, *lever);
    }
    v
}

/// The cost of `lever` on type `id`: `TYPE=NAME`, `TYPE=KIND`, `NAME`,
/// `KIND` (name with its factor, kind without), the first given.
fn cost_of(costs: &BTreeMap<String, f64>, id: &str, lever: Lever) -> Option<f64> {
    let name = lever.name();
    let kind = lever.kind().to_string();
    [format!("{id}={name}"), format!("{id}={kind}"), name.clone(), kind].iter().find_map(|k| costs.get(k).copied())
}

/// Checks the costs' keys and values and the budget.
fn check_costs(options: &ImproveOptions, types: &BTreeMap<&str, usize>) -> Result<(), BoxError> {
    for (key, &cost) in &options.costs {
        let (ty, lever) = key.split_once('=').map_or((None, key.as_str()), |(t, l)| (Some(t), l));
        if let Some(t) = ty {
            if !types.contains_key(t) {
                return Err(format!("cost {key}: {t} is not an equipment type in the line").into());
            }
        }
        if !["tool", "setups", "repairs", "pm", "split", "merge", "cover"].contains(&lever) {
            lever.parse::<Lever>().map_err(|e| format!("cost {key}: {e}"))?;
        }
        if !cost.is_finite() || cost < 0.0 {
            return Err(format!("cost {key}: {cost} is not a cost (finite, at least 0)").into());
        }
    }
    if !options.costs.is_empty() && options.greedy == 0 {
        return Err("costs need the greedy build".into());
    }
    if !options.price_factors.is_empty() && options.budgets.is_empty() {
        return Err("price factors need budgets".into());
    }
    if let Some(f) = options.price_factors.iter().find(|f| !f.is_finite() || **f <= 0.0) {
        return Err(format!("price factor {f} is not finite and above 0").into());
    }
    for &b in options.budget.iter().chain(&options.budgets) {
        if options.costs.is_empty() {
            return Err("a budget needs costs".into());
        }
        if !b.is_finite() || b < 0.0 {
            return Err(format!("budget {b} is not finite and at least 0").into());
        }
    }
    Ok(())
}

/// What levers pulled together gain ([`ImproveOptions::combos`]).
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct Combo {
    /// The parts: (equipment type, lever).
    pub parts: Vec<(String, Lever)>,
    /// Mean cycle time as given minus with all parts, hours (paired by seed).
    pub cycle_time_h: Option<f64>,
    /// Half-width of its 95 % interval.
    pub cycle_time_ci95: Option<f64>,
    /// Lots shipped with all parts minus as given.
    pub shipped: f64,
    /// Half-width of its 95 % interval.
    pub shipped_ci95: Option<f64>,
    /// Sum of the parts' cycle time gains, each alone.
    pub parts_cycle_time_h: Option<f64>,
    /// The combination's gain minus the sum of its parts', hours (per seed,
    /// then the mean; above 0: they help each other, below: they overlap).
    pub interaction_h: Option<f64>,
    /// Half-width of its 95 % interval.
    pub interaction_ci95: Option<f64>,
    /// The runs with all parts, by seed.
    pub runs: Vec<Run>,
}

/// Parses a combination `TYPE=LEVER+TYPE=LEVER...` (levers as [`Lever`]
/// parses them).
///
/// # Errors
///
/// A part without `=` or with a lever that does not parse.
pub fn parse_combo(s: &str) -> Result<Vec<(String, Lever)>, String> {
    s.split('+')
        .map(|part| {
            let (ty, lever) = part.split_once('=').ok_or_else(|| format!("{part:?} is not TYPE=LEVER"))?;
            Ok((ty.trim().to_string(), lever.trim().parse()?))
        })
        .collect()
}

/// Mean and 95 % half-width (Student's t; `None` below two values).
pub(crate) fn mean_ci(xs: &[f64]) -> (Option<f64>, Option<f64>) {
    let n = xs.len();
    if n == 0 {
        return (None, None);
    }
    let mean = xs.iter().sum::<f64>() / n as f64;
    let hw = (n >= 2).then(|| {
        let var = xs.iter().map(|x| (x - mean) * (x - mean)).sum::<f64>() / (n - 1) as f64;
        t95(n - 1) * (var / n as f64).sqrt()
    });
    (Some(mean), hw)
}

/// Pulls `lever` on type `id` in `v`, on top of what it holds; false when
/// the type has nothing the lever changes.
fn pull(s: &Setup, v: &mut Variant, id: &str, lever: Lever) -> bool {
    match lever {
        Lever::Tool => {
            let groups = v.groups.get_or_insert_with(|| s.groups.clone());
            let line = v.line.get_or_insert_with(|| s.line.clone());
            let mut any = false;
            for g in groups.iter_mut().filter(|g| g.equipment_type == id) {
                let Some(mut p) = line.placements.iter().rev().find(|p| p.tool_group == g.id).cloned() else {
                    continue;
                };
                let taken: BTreeSet<&str> = line.placements.iter().map(|p| p.tool_id.as_str()).collect();
                p.tool_id = new_tool_id(&g.id, g.count + 1, &taken);
                g.count += 1;
                line.placements.push(p);
                any = true;
            }
            any
        }
        Lever::Repairs(_)
        | Lever::Failures(_)
        | Lever::Scrap(_)
        | Lever::Pm(_)
        | Lever::Split { .. }
        | Lever::Merge { .. }
        | Lever::Cover { .. }
        | Lever::Alike => {
            let Some(eq) = v.equipment.get(id).and_then(|e| lever.scale(e)) else { return false };
            v.equipment.insert(id.to_string(), eq);
            true
        }
        Lever::Setups(f) => {
            let Some(eq) = v.equipment.get(id) else { return false };
            let groups: BTreeSet<&str> =
                s.groups.iter().filter(|g| g.equipment_type == id).map(|g| g.id.as_str()).collect();
            let routes = v.routes.as_ref().unwrap_or(&s.fab.routes);
            let steps = || routes.values().flat_map(|r| &r.steps);
            let timed = eq.setup_changes.iter().any(|c| c.setup_min > 0.0)
                || steps()
                    .any(|st| groups.contains(st.tool_group.as_str()) && st.setup.is_some() && st.setup_min > 0.0);
            if !timed {
                return false;
            }
            let Some(eq) = lever.scale(eq) else { return false };
            v.equipment.insert(id.to_string(), eq);
            let routes = v.routes.get_or_insert_with(|| s.fab.routes.clone());
            for st in routes.values_mut().flat_map(|r| &mut r.steps) {
                if groups.contains(st.tool_group.as_str()) && st.setup.is_some() {
                    st.setup_min *= f;
                }
            }
            true
        }
    }
}

impl Improvement {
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

/// A tool id `{group}-{nn}` not in `taken`, from `n` on.
fn new_tool_id(group: &str, mut n: u32, taken: &BTreeSet<&str>) -> String {
    loop {
        let id = format!("{group}-{n:02}");
        if !taken.contains(id.as_str()) {
            return id;
        }
        n += 1;
    }
}

/// Tries each lever on each equipment type in turn and runs the line on the
/// same seeds: the paired differences in cycle time and lots shipped are
/// what the lever gains, so a tool more can be weighed against shorter
/// setups, repairs or PMs (or one type against another). A new tool stands where its
/// group's last one does and draws its own random numbers; with
/// `pm_stagger` the group's PMs spread over one tool more. `progress` sees
/// each case as it ends.
pub fn improve_line(
    spec: &Path,
    opts: &Options,
    options: &ImproveOptions,
    progress: &mut dyn FnMut(&Gain),
) -> Result<Improvement, BoxError> {
    if options.seeds == 0 {
        return Err("improve needs at least one seed".into());
    }
    if options.objective == Objective::ShippedFirst && options.seeds < 2 {
        return Err("shipped-first needs at least two seeds".into());
    }
    options.objective.check()?;
    let mut s = setup(spec, opts)?;
    with_base(&mut s, &options.base)?;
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
    let levers = if options.levers.is_empty() {
        vec![Lever::Tool, Lever::Setups(0.5), Lever::Repairs(0.5), Lever::Pm(0.5)]
    } else {
        options.levers.clone()
    };
    let chosen = |id: &str| options.types.is_empty() || options.types.iter().any(|t| t == id);
    let mut cases: Vec<(String, Lever, usize)> = Vec::new();
    let mut variants = Vec::new();
    let mut part_of: BTreeMap<(String, String), usize> = BTreeMap::new();
    let mut single = |id: &str, lever: Lever, cases: &mut Vec<(String, Lever, usize)>| -> Option<usize> {
        if let Some(&c) = part_of.get(&(id.to_string(), lever.name())) {
            return Some(c);
        }
        let mut v = Variant::new(s.fab.equipment.clone());
        if !pull(&s, &mut v, id, lever) {
            return None;
        }
        cases.push((id.to_string(), lever, tools[id]));
        variants.push(v);
        part_of.insert((id.to_string(), lever.name()), cases.len() - 1);
        Some(cases.len() - 1)
    };
    if options.combos.is_empty() || !options.types.is_empty() || !options.levers.is_empty() {
        for &lever in &levers {
            for &id in tools.keys().filter(|id| chosen(id)) {
                single(id, lever, &mut cases);
            }
        }
    }
    // each combination's parts run alone too, for the sum of their gains
    let mut combo_parts: Vec<Vec<usize>> = Vec::new();
    for combo in &options.combos {
        if combo.is_empty() {
            return Err("a combination needs at least one part".into());
        }
        let mut parts = Vec::new();
        for (id, lever) in combo {
            if !tools.contains_key(id.as_str()) {
                return Err(format!("{id}: not an equipment type in the line").into());
            }
            let c = single(id, *lever, &mut cases).ok_or_else(|| format!("{id}: {} changes nothing", lever.name()))?;
            parts.push(c);
        }
        combo_parts.push(parts);
    }
    drop(single);
    let n_single = variants.len();
    for combo in &options.combos {
        variants.push(pulled(&s, combo));
    }
    if cases.is_empty() {
        return Err("no lever applies to the chosen types".into());
    }
    check_costs(options, &tools)?;
    if options.confirm_seeds > 0 && options.greedy == 0 {
        return Err("confirming the set needs the greedy build".into());
    }
    if options.confirm_seeds == 1 {
        return Err("confirming the set needs at least 2 seeds".into());
    }
    if options.refine > 0 && options.greedy == 0 {
        return Err("refining the set needs the greedy build".into());
    }
    if options.refine_seeds > 0 && options.refine == 0 {
        return Err("seeds to refine with need the refining".into());
    }
    if options.refine_seeds > 0 && options.refine_seeds <= options.seeds {
        return Err(format!("refining needs more seeds than the build's {}", options.seeds).into());
    }
    if options.max_seeds > 0 && options.greedy == 0 {
        return Err("more seeds for unclear levers need the greedy build".into());
    }
    if options.rerank > 0 && options.greedy == 0 {
        return Err("ranking the levers again needs the greedy build".into());
    }
    if options.max_seeds > options.seeds && options.refine > 0 && options.refine_seeds < options.max_seeds {
        return Err(
            format!("refining a set built on up to {} seeds needs as many to refine with", options.max_seeds).into()
        );
    }
    if !options.worths.is_empty() && options.greedy == 0 {
        return Err("sets for several worths need the greedy build".into());
    }
    for &w in &options.worths {
        Objective::Worth(w).check()?;
    }
    if options.tune.is_some() && options.greedy == 0 {
        return Err("tuning the release limit needs the greedy build".into());
    }
    if options.greedy > 0 && !options.costs.is_empty() {
        if let Some((id, lever, _)) = cases.iter().find(|(id, lever, _)| cost_of(&options.costs, id, *lever).is_none())
        {
            return Err(format!("no cost for {id}={}", lever.name()).into());
        }
    }
    let mut gains = Vec::new();
    let mut combo_runs: Vec<Vec<Run>> = Vec::new();
    let mut part_runs: Vec<Vec<Run>> = Vec::new();
    let baseline = run_paired(&s, &variants, opts.seed, options.seeds, None, &mut |c, baseline, with| {
        if c >= n_single {
            combo_runs.push(with);
            return;
        }
        part_runs.push(with.clone());
        let (ty, lever, n) = &cases[c];
        let ct = paired_difference(&with, baseline, |r| r.cycle_time_h);
        let sh = paired_difference(baseline, &with, |r| Some(r.shipped as f64));
        let worth = options.objective.worth(&with, baseline);
        let gain = Gain {
            type_id: ty.clone(),
            lever: *lever,
            tools: *n,
            cycle_time_h: ct.map(|c| c.0),
            cycle_time_ci95: ct.and_then(|c| c.1),
            shipped: sh.map_or(0.0, |c| c.0),
            shipped_ci95: sh.and_then(|c| c.1),
            worth: worth.map(|c| c.0),
            worth_ci95: worth.and_then(|c| c.1),
            runs: with,
        };
        progress(&gain);
        gains.push(gain);
    })?;
    sort_gains(options.objective, &mut gains);
    let combos = options
        .combos
        .iter()
        .zip(&combo_parts)
        .zip(combo_runs)
        .map(|((combo, parts), with)| {
            let ct = paired_difference(&with, &baseline, |r| r.cycle_time_h);
            let sh = paired_difference(&baseline, &with, |r| Some(r.shipped as f64));
            // per seed: the combination's gain minus its parts' gains
            let ds: Option<Vec<f64>> = (0..baseline.len())
                .map(|k| {
                    let base = baseline[k].cycle_time_h?;
                    let mut d = base - with[k].cycle_time_h?;
                    for &p in parts {
                        d -= base - part_runs[p][k].cycle_time_h?;
                    }
                    Some(d)
                })
                .collect();
            let (interaction_h, interaction_ci95) = ds.map_or((None, None), |ds| mean_ci(&ds));
            let parts_cycle_time_h = parts
                .iter()
                .map(|&p| paired_difference(&part_runs[p], &baseline, |r| r.cycle_time_h).map(|c| c.0))
                .sum::<Option<f64>>();
            Combo {
                parts: combo.clone(),
                cycle_time_h: ct.map(|c| c.0),
                cycle_time_ci95: ct.and_then(|c| c.1),
                shipped: sh.map_or(0.0, |c| c.0),
                shipped_ci95: sh.and_then(|c| c.1),
                parts_cycle_time_h,
                interaction_h,
                interaction_ci95,
                runs: with,
            }
        })
        .collect();
    let mut tried = Tried::new(&baseline, &gains);
    let (greedy, mut set) = if options.greedy > 0 {
        build_greedy(&s, opts, options, options.budget, &gains, &mut tried)?
    } else {
        (Vec::new(), Variant::new(s.fab.equipment.clone()))
    };
    let confirmed = confirm_greedy(&s, opts, options, &greedy)?;
    let refined = refine_set(&s, opts, options, &baseline, &gains, &greedy, confirmed.as_ref(), &mut tried)?;
    if let Some(r) = &refined {
        set = pulled(&s, &r.set);
    }
    let later = confirmed.as_ref().map(|c| c.baseline.as_slice());
    let (mut curve, prices) = curves(&s, opts, options, &gains, &mut tried)?;
    confirm_curve(&s, opts, options, &mut curve, later)?;
    let worths = worth_points(&s, opts, options, &gains, &mut tried, later)?;
    drop(s);
    let tuned = match &options.tune {
        Some(t) => Some(tune_set(spec, opts, options.seeds, t, &options.base, set)?),
        None => None,
    };
    Ok(Improvement { baseline, gains, combos, greedy, confirmed, refined, curve, worths, prices, tuned })
}

/// The gains, the best by `objective` first.
fn sort_gains(objective: Objective, gains: &mut [Gain]) {
    let value = |g: &Gain| match (objective, g.cycle_time_h) {
        (Objective::CycleTime, None) => (0, f64::NEG_INFINITY),
        (o, _) => (o.of(g).class, o.of(g).value),
    };
    gains.sort_by(|a, b| by_merit(value(b), value(a)).then_with(|| a.type_id.cmp(&b.type_id)));
}

/// The release-limit search on the line as given, then with `set`'s parts
/// against the given line's lots shipped without control (per seed).
fn tune_set(
    spec: &Path,
    opts: &Options,
    seeds: u32,
    tuning: &Tuning,
    levers: &[(String, Lever)],
    set: Variant,
) -> Result<TunedSet, BoxError> {
    let base = uncontrolled(opts);
    let mut s = setup(spec, &base)?;
    with_base(&mut s, levers)?;
    let mut tuning = tuning.clone();
    tuning.seeds = seeds;
    tuning.max_seeds = 0;
    tuning.target_shipped = None;
    tuning.target_by_seed = Vec::new();
    let given = tune_on(&s, &base, &tuning, &mut |_| {})?;
    let none = &given.trials[0].runs;
    let mean = shipped_mean(none);
    tuning.target_by_seed = none.iter().map(|r| r.shipped as f64 - tuning.max_loss * mean).collect();
    apply(&mut s, set);
    let with_set = tune_on(&s, &base, &tuning, &mut |_| {})?;
    Ok(TunedSet { given, with_set })
}

/// Writes a variant's routes, groups, line and equipment into `s`.
fn apply(s: &mut Setup, v: Variant) {
    let Variant { routes, groups, line, equipment } = v;
    if let Some(r) = routes {
        s.fab.routes = r;
    }
    if let Some(g) = groups {
        s.groups = g;
    }
    if let Some(l) = line {
        s.line = l;
    }
    s.fab.equipment = equipment;
}

/// Pulls the base levers on `s` (each must change something).
pub(crate) fn with_base(s: &mut Setup, levers: &[(String, Lever)]) -> Result<(), BoxError> {
    if levers.is_empty() {
        return Ok(());
    }
    let mut v = Variant::new(s.fab.equipment.clone());
    for (id, lever) in splits_last(levers) {
        if !s.groups.iter().any(|g| &g.equipment_type == id) {
            return Err(format!("base {id}: not an equipment type in the line").into());
        }
        if !pull(s, &mut v, id, *lever) {
            return Err(format!("base {id}: {} changes nothing", lever.name()).into());
        }
    }
    apply(s, v);
    Ok(())
}

/// Whether a gain's 95 % interval lies above 0 (one seed: the gain itself).
fn clearly_positive(d: Option<(f64, Option<f64>)>) -> bool {
    d.is_some_and(|(m, hw)| m > hw.unwrap_or(0.0))
}

/// A lever's step on top of the set whose runs are `current`; kept when it
/// clearly adds.
fn greedy_step(
    part: (String, Lever),
    replaces: Option<Lever>,
    cost: Option<f64>,
    objective: Objective,
    baseline: &[Run],
    current: &[Run],
    with: Vec<Run>,
) -> GreedyStep {
    let added = paired_difference(&with, current, |r| r.cycle_time_h);
    let added_lots = paired_difference(current, &with, |r| Some(r.shipped as f64));
    let ct = paired_difference(&with, baseline, |r| r.cycle_time_h);
    let sh = paired_difference(baseline, &with, |r| Some(r.shipped as f64));
    let worth = objective.worth(&with, current);
    let kept = objective.judge(added_lots, added, worth).clear;
    GreedyStep {
        part,
        kept,
        replaces,
        cost,
        added_h: added.map(|c| c.0),
        added_ci95: added.and_then(|c| c.1),
        added_shipped: added_lots.map_or(0.0, |c| c.0),
        added_shipped_ci95: added_lots.and_then(|c| c.1),
        added_worth: worth.map(|c| c.0),
        added_worth_ci95: worth.and_then(|c| c.1),
        cycle_time_h: ct.map(|c| c.0),
        cycle_time_ci95: ct.and_then(|c| c.1),
        shipped: sh.map_or(0.0, |c| c.0),
        shipped_ci95: sh.and_then(|c| c.1),
        runs: with,
    }
}

/// The kept levers of `greedy` stacked again in their order on the
/// `confirm_seeds` seeds after the build's, then the clear ones alone.
fn confirm_greedy(
    s: &Setup,
    opts: &Options,
    options: &ImproveOptions,
    greedy: &[GreedyStep],
) -> Result<Option<ConfirmedSet>, BoxError> {
    let kept: Vec<GreedyStep> = greedy.iter().filter(|g| g.kept).cloned().collect();
    if options.confirm_seeds == 0 || kept.is_empty() {
        return Ok(None);
    }
    let seed = opts.seed + u64::from(options.most_seeds());
    let stacked: Vec<Variant> = (1..=kept.len()).map(|n| pulled(s, &parts_of(&set_of(&kept[..n])))).collect();
    let mut runs: Vec<Vec<Run>> = Vec::new();
    let baseline = run_paired(s, &stacked, seed, options.confirm_seeds, None, &mut |_, _, w| runs.push(w))?;
    drop(stacked);
    let steps: Vec<GreedyStep> = kept
        .iter()
        .enumerate()
        .map(|(i, g)| {
            let before = if i == 0 { &baseline } else { &runs[i - 1] };
            greedy_step(g.part.clone(), g.replaces, g.cost, options.objective, &baseline, before, runs[i].clone())
        })
        .collect();
    let clear = parts_of(&set_of(&steps));
    let trimmed = if clear.is_empty() || clear == parts_of(&set_of(&kept)) {
        None
    } else {
        let v = pulled(s, &clear);
        let mut with = Vec::new();
        run_paired(s, &[v], seed, options.confirm_seeds, Some(&baseline), &mut |_, _, w| with = w)?;
        let whole = &runs[runs.len() - 1];
        let ct = paired_difference(&with, &baseline, |r| r.cycle_time_h);
        let sh = paired_difference(&baseline, &with, |r| Some(r.shipped as f64));
        let lost = paired_difference(whole, &with, |r| r.cycle_time_h);
        let lost_lots = paired_difference(&with, whole, |r| Some(r.shipped as f64));
        Some(TrimmedSet {
            cycle_time_h: ct.map(|c| c.0),
            cycle_time_ci95: ct.and_then(|c| c.1),
            shipped: sh.map_or(0.0, |c| c.0),
            shipped_ci95: sh.and_then(|c| c.1),
            lost_h: lost.map(|c| c.0),
            lost_ci95: lost.and_then(|c| c.1),
            lost_shipped: lost_lots.map_or(0.0, |c| c.0),
            lost_shipped_ci95: lost_lots.and_then(|c| c.1),
            runs: with,
        })
    };
    Ok(Some(ConfirmedSet { baseline, steps, trimmed }))
}

/// What tells a set, see [`set_key`].
type SetKey = Vec<(String, String)>;

/// A set's levers and runs.
type KeptSet = (Vec<(String, Lever)>, Vec<Run>);

/// The greedy builds' sets so far, each on the build's first seeds: at least
/// [`ImproveOptions::seeds`], more where a step was unclear.
struct Tried {
    /// The runs of every set tried.
    runs: BTreeMap<SetKey, Vec<Run>>,
    /// Those a build kept, every lever clear when it came.
    kept: BTreeMap<SetKey, KeptSet>,
}

impl Tried {
    /// The line as given (the empty set) and each lever alone have run.
    fn new(baseline: &[Run], gains: &[Gain]) -> Self {
        let mut runs: BTreeMap<SetKey, Vec<Run>> =
            gains.iter().map(|g| (set_key(&[(g.type_id.clone(), g.lever)]), g.runs.clone())).collect();
        runs.insert(SetKey::new(), baseline.to_vec());
        Self { runs, kept: BTreeMap::new() }
    }

    /// The line as given's runs, on as many seeds as any set's.
    fn given(&self) -> &[Run] {
        &self.runs[&SetKey::new()]
    }

    /// Runs the sets on the seeds up to the `n`th that they lack.
    fn extend(&mut self, s: &Setup, seed: u64, n: usize, sets: &[&[(String, Lever)]]) -> Result<(), BoxError> {
        // those lacking the same seeds together
        let mut lack: BTreeMap<usize, Vec<(SetKey, Variant)>> = BTreeMap::new();
        for set in sets {
            let key = set_key(set);
            let has = self.runs.get(&key).map_or(0, Vec::len);
            let of = lack.entry(has).or_default();
            if has < n && !of.iter().any(|x| x.0 == key) {
                of.push((key, pulled(s, set)));
            }
        }
        for (has, new) in lack.into_iter().filter(|l| !l.1.is_empty()) {
            let (keys, variants): (Vec<SetKey>, Vec<Variant>) = new.into_iter().unzip();
            let known = self.given().to_vec();
            run_paired(s, &variants, seed + has as u64, (n - has) as u32, Some(&known), &mut |i, _, with| {
                self.runs.entry(keys[i].clone()).or_default().extend(with);
            })?;
        }
        Ok(())
    }
}

/// What tells one set's line from another's: its tools in the order added
/// (they stand in the line in it), then the cuts, whose order changes
/// nothing (a set has one of a kind per type), sorted.
fn set_key(set: &[(String, Lever)]) -> SetKey {
    let part = |g: &(String, Lever)| (g.0.clone(), g.1.name());
    let mut cuts: Vec<_> = set.iter().filter(|g| g.1 != Lever::Tool).map(part).collect();
    cuts.sort();
    set.iter().filter(|g| g.1 == Lever::Tool).map(part).chain(cuts).collect()
}

/// The options with one kind's costs times a price factor, for each kind
/// the gains have.
fn priced(options: &ImproveOptions, gains: &[Gain]) -> Vec<(&'static str, f64, ImproveOptions)> {
    let mut cases = Vec::new();
    for kind in ["tool", "setups", "repairs", "pm", "split", "merge", "cover"] {
        if !gains.iter().any(|g| g.lever.kind() == kind) {
            continue;
        }
        for &factor in &options.price_factors {
            let mut o = options.clone();
            for (key, cost) in &mut o.costs {
                let lever = key.split_once('=').map_or(key.as_str(), |(_, l)| l);
                if lever.split(':').next() == Some(kind) {
                    *cost *= factor;
                }
            }
            cases.push((kind, factor, o));
        }
    }
    cases
}

/// The budgets asked for, cheapest first, each once.
fn budgets_of(options: &ImproveOptions) -> Vec<f64> {
    let mut budgets = options.budgets.clone();
    budgets.sort_by(f64::total_cmp);
    budgets.dedup();
    budgets
}

/// The curves at the prices given and changed: the greedy build under each
/// budget and prices first, then for each the best of all sets kept on the
/// way in any of them that it can pay.
fn curves(
    s: &Setup,
    opts: &Options,
    options: &ImproveOptions,
    gains: &[Gain],
    tried: &mut Tried,
) -> Result<(Vec<BudgetPoint>, Vec<PriceCase>), BoxError> {
    let budgets = budgets_of(options);
    let cases = priced(options, gains);
    let mut built = Vec::new();
    for o in std::iter::once(options).chain(cases.iter().map(|c| &c.2)) {
        let mut sets = Vec::new();
        for &b in &budgets {
            sets.push(parts_of(&set_of(&build_greedy(s, opts, o, Some(b), gains, tried)?.0)));
        }
        built.push(sets);
    }
    let mut chosen = std::iter::once(options)
        .chain(cases.iter().map(|c| &c.2))
        .zip(&built)
        .map(|(o, own)| choose(o, &budgets, own, tried.given(), tried));
    let given = chosen.next().unwrap_or_default();
    let prices =
        cases.iter().zip(chosen).map(|(c, curve)| PriceCase { kind: c.0.into(), factor: c.1, curve }).collect();
    Ok((given, prices))
}

/// For each budget the kept set that gains most of those it can pay; its
/// `own` build's when none gains more. By `ShippedFirst` a set gains more
/// when it clearly ships more, or ships no fewer in less time.
fn choose(
    options: &ImproveOptions,
    budgets: &[f64],
    own: &[Vec<(String, Lever)>],
    baseline: &[Run],
    tried: &Tried,
) -> Vec<BudgetPoint> {
    let cost = |set: &[(String, Lever)]| cost_of_parts(options, set);
    let ahead = |with: &[Run], than: &[Run]| match options.objective {
        Objective::ShippedFirst => options.objective.better(with, than).ahead,
        o => {
            // on the seeds both have
            let n = with.len().min(than.len());
            o.better(&with[..n], baseline).value > o.better(&than[..n], baseline).value
        }
    };
    let mut curve: Vec<BudgetPoint> = Vec::new();
    for (&budget, own) in budgets.iter().zip(own) {
        let mut set = own;
        let mut runs = tried.kept.get(&set_key(own)).map_or(baseline, |k| k.1.as_slice());
        for (other, with) in tried.kept.values() {
            if cost(other) <= budget && ahead(with, runs) {
                (set, runs) = (other, with);
            }
        }
        let before = curve.last().map_or(baseline, |p| p.gain.runs.as_slice());
        let gain = SetGain::new(baseline, before, runs.to_vec());
        curve.push(BudgetPoint {
            budget,
            cost: cost(set),
            set: set.clone(),
            own_build: set_key(set) == set_key(own),
            gain,
            confirmed: None,
        });
    }
    curve
}

/// Runs the curve's sets on the confirming seeds. `later`: the line as given
/// on them, when it has run.
fn confirm_curve(
    s: &Setup,
    opts: &Options,
    options: &ImproveOptions,
    curve: &mut [BudgetPoint],
    later: Option<&[Run]>,
) -> Result<(), BoxError> {
    let of: Vec<&[(String, Lever)]> = curve.iter().map(|p| p.set.as_slice()).collect();
    let (_, gains) = confirm_sets(s, opts, options, &of, later)?;
    for (p, gain) in curve.iter_mut().zip(gains) {
        p.confirmed = Some(gain);
    }
    Ok(())
}

/// The line as given and each set's gain, `more` against the one before, on
/// the confirming seeds (nothing without).
fn confirm_sets(
    s: &Setup,
    opts: &Options,
    options: &ImproveOptions,
    of: &[&[(String, Lever)]],
    later: Option<&[Run]>,
) -> Result<(Vec<Run>, Vec<SetGain>), BoxError> {
    if options.confirm_seeds == 0 || of.is_empty() {
        return Ok((Vec::new(), Vec::new()));
    }
    // each different set once; an empty one is the line as given
    let mut sets: Vec<&[(String, Lever)]> = Vec::new();
    for &p in of {
        if !p.is_empty() && !sets.contains(&p) {
            sets.push(p);
        }
    }
    let index: Vec<Option<usize>> = of.iter().map(|p| sets.iter().position(|x| x == p)).collect();
    let variants: Vec<Variant> = sets.iter().map(|x| pulled(s, x)).collect();
    let seed = opts.seed + u64::from(options.most_seeds());
    let mut runs: Vec<Vec<Run>> = Vec::new();
    let given = run_paired(s, &variants, seed, options.confirm_seeds, later, &mut |_, _, w| runs.push(w))?;
    let mut before = &given;
    let mut gains = Vec::new();
    for i in index {
        let with = i.map_or(&given, |i| &runs[i]);
        gains.push(SetGain::new(&given, before, with.clone()));
        before = with;
    }
    Ok((given, gains))
}

/// The set for each worth of an hour asked for, the least first: the greedy
/// build for each first, then for each the best of all sets kept on the way
/// that the budget pays.
fn worth_points(
    s: &Setup,
    opts: &Options,
    options: &ImproveOptions,
    gains: &[Gain],
    tried: &mut Tried,
    later: Option<&[Run]>,
) -> Result<Vec<WorthPoint>, BoxError> {
    let mut worths = options.worths.clone();
    worths.sort_by(f64::total_cmp);
    worths.dedup();
    let mut built = Vec::new();
    for w in worths {
        let o = options.clone().with(|o| o.objective = Objective::of_worth(w, options.worths_lead));
        // the gains as `objective` of this worth finds them
        let mut gains = gains.to_vec();
        for g in &mut gains {
            let worth = o.objective.worth(&g.runs, tried.given());
            (g.worth, g.worth_ci95) = (worth.map(|c| c.0), worth.and_then(|c| c.1));
        }
        sort_gains(o.objective, &mut gains);
        let own = parts_of(&set_of(&build_greedy(s, opts, &o, options.budget, &gains, tried)?.0));
        built.push((w, o, own));
    }
    let budget = options.budget.unwrap_or(f64::INFINITY);
    let mut points: Vec<WorthPoint> = Vec::new();
    for (w, o, own) in built {
        let best = choose(&o, &[budget], &[own], tried.given(), tried).remove(0);
        let before = points.last().map_or(tried.given(), |p| p.gain.runs.as_slice());
        points.push(WorthPoint {
            worth: w,
            value: o.objective.worth(&best.gain.runs, tried.given()),
            gain: SetGain::of(o.objective, tried.given(), before, best.gain.runs),
            set: best.set,
            cost: best.cost,
            own_build: best.own_build,
            confirmed: None,
            confirmed_value: None,
        });
    }
    let sets: Vec<Vec<(String, Lever)>> = points.iter().map(|p| p.set.clone()).collect();
    let (given, confirmed) =
        confirm_sets(s, opts, options, &sets.iter().map(Vec::as_slice).collect::<Vec<_>>(), later)?;
    let mut before = given.clone();
    for (p, gain) in points.iter_mut().zip(confirmed) {
        let objective = Objective::of_worth(p.worth, options.worths_lead);
        p.confirmed_value = objective.worth(&gain.runs, &given);
        let gain = SetGain::of(objective, &given, &before, gain.runs);
        before.clone_from(&gain.runs);
        p.confirmed = Some(gain);
    }
    Ok(points)
}

/// A lever the greedy build may try next.
#[derive(Clone, Copy)]
struct Candidate {
    /// Its index in those left.
    i: usize,
    /// The set's lever it would take the place of.
    slot: Option<usize>,
    /// What it costs more.
    more: f64,
    rank: (i8, f64),
}

/// The lever replaced, if any, and the merit's class and value.
type Added = (Option<Lever>, (i8, f64));

/// The greedy build: the levers clear alone (`gains`, most first) pulled on
/// top of the set so far, kept while they clearly add to it. A deeper cut
/// takes the place of the one the set holds; what it gains and costs more
/// than that one decides when it is tried. With `rerank` the first in line
/// run on top of the set before one of them is chosen.
fn build_greedy(
    s: &Setup,
    opts: &Options,
    options: &ImproveOptions,
    budget: Option<f64>,
    gains: &[Gain],
    tried: &mut Tried,
) -> Result<(Vec<GreedyStep>, Variant), BoxError> {
    let mut steps = Vec::new();
    let mut set: Vec<&Gain> = Vec::new();
    let mut held_levers: Vec<(String, Lever)> = Vec::new();
    let (seeds, most) = (options.seeds as usize, options.most_seeds() as usize);
    let mut spent = 0.0;
    let costed = !options.costs.is_empty();
    let cost = |g: &Gain| costed.then(|| cost_of(&options.costs, &g.type_id, g.lever).unwrap_or(0.0));
    let objective = options.objective;
    // lots and hours have no common price: with costs, lots first goes by
    // hours per cost and looks at the lots when it keeps
    let by_hours = costed && objective == Objective::ShippedFirst;
    // most gain, or most per cost, free ones first
    let rank_of = |(class, value): (i8, f64), more: f64| {
        let per = if !costed {
            value
        } else if more > 0.0 {
            value / more
        } else {
            f64::INFINITY
        };
        (class, per)
    };
    let mut left: Vec<&Gain> = gains.iter().filter(|g| options.tries(g)).collect();
    // what a lever added, in the place of which, when last run on a set
    let mut added: BTreeMap<(String, String), Added> = BTreeMap::new();
    let name = |g: &Gain| (g.type_id.clone(), g.lever.name());
    let with_lever = |set: &[&'_ Gain], slot: Option<usize>, g: &Gain| -> Vec<(String, Lever)> {
        let mut levers: Vec<(String, Lever)> = set.iter().map(|g| (g.type_id.clone(), g.lever)).collect();
        match slot {
            Some(j) => levers[j] = (g.type_id.clone(), g.lever),
            None => levers.push((g.type_id.clone(), g.lever)),
        }
        levers
    };
    loop {
        // what still fits, the best first; equals keep the gains' order
        let mut line: Vec<Candidate> = Vec::new();
        for (i, g) in left.iter().enumerate() {
            let slot = set.iter().position(|h| h.type_id == g.type_id && h.lever.same_kind(g.lever));
            let held = slot.map(|j| set[j]);
            let (gain, more) = match held {
                None if set.len() == options.greedy => continue,
                None => (objective.of(g), cost(g).unwrap_or(0.0)),
                Some(h) => (objective.of_more(g, h), cost(g).unwrap_or(0.0) - cost(h).unwrap_or(0.0)),
            };
            // never back to a shallower cut, nor to one that gains no more
            if held.is_some_and(|h| !g.lever.deeper_than(h.lever) || !gain.ahead) {
                continue;
            }
            if budget.is_some_and(|b| costed && spent + more > b) {
                continue;
            }
            let alone = if by_hours {
                let hours = |g: &Gain| g.cycle_time_h.unwrap_or(0.0);
                (0, hours(g) - held.map_or(0.0, hours))
            } else {
                (gain.class, gain.value)
            };
            let gain = added.get(&name(g)).filter(|a| a.0 == held.map(|h| h.lever)).map_or(alone, |a| a.1);
            line.push(Candidate { i, slot, more, rank: rank_of(gain, more) });
        }
        line.sort_by(|a, b| by_merit(b.rank, a.rank));
        let before = set_key(&held_levers);
        if options.rerank > 1 && !set.is_empty() {
            line.truncate(options.rerank);
            let sets: Vec<_> = line.iter().map(|c| with_lever(&set, c.slot, left[c.i])).collect();
            tried.extend(s, opts.seed, seeds, &sets.iter().map(Vec::as_slice).collect::<Vec<_>>())?;
            for (c, levers) in line.iter_mut().zip(&sets) {
                let (with, current) = (&tried.runs[&set_key(levers)], &tried.runs[&before]);
                let n = with.len().min(current.len());
                let by = if by_hours { Objective::CycleTime } else { objective };
                let merit = by.better(&with[..n], &current[..n]);
                let gain = (merit.class, merit.value);
                added.insert(name(left[c.i]), (c.slot.map(|j| set[j].lever), gain));
                c.rank = rank_of(gain, c.more);
            }
            line.sort_by(|a, b| by_merit(b.rank, a.rank));
        }
        let Some(&Candidate { i, slot, .. }) = line.first() else { break };
        let g = left.remove(i);
        let levers = with_lever(&set, slot, g);
        let mut trial = set.clone();
        let replaces = slot.map(|j| std::mem::replace(&mut trial[j], g));
        if replaces.is_none() {
            trial.push(g);
        }
        let parts = set_key(&levers);
        tried.extend(s, opts.seed, seeds, &[&levers])?;
        // on the seeds both have, more while they do not tell
        let mut n = tried.runs[&parts].len().min(tried.runs[&before].len());
        let step = loop {
            let part = (g.type_id.clone(), g.lever);
            let (given, current, with) = (tried.given(), &tried.runs[&before][..n], tried.runs[&parts][..n].to_vec());
            let step = greedy_step(part, replaces.map(|h| h.lever), cost(g), objective, &given[..n], current, with);
            if n >= most || objective.decided(&step) {
                break step;
            }
            n = (n + seeds).min(most);
            tried.extend(s, opts.seed, n, &[&[], &held_levers, &levers])?;
        };
        if step.kept {
            spent += cost(g).unwrap_or(0.0) - replaces.and_then(cost).unwrap_or(0.0);
            let with = tried.runs[&parts].clone();
            tried.kept.entry(parts).and_modify(|k| k.1.clone_from(&with)).or_insert_with(|| (levers.clone(), with));
            set = trial;
            held_levers = levers;
        }
        steps.push(step);
    }
    Ok((steps, variant_of(s, &set)))
}

/// What a set costs under the options' costs (0 without).
fn cost_of_parts(options: &ImproveOptions, set: &[(String, Lever)]) -> f64 {
    // an empty f64 sum is -0.0
    set.iter().filter_map(|(id, l)| cost_of(&options.costs, id, *l)).sum::<f64>() + 0.0
}

/// The runs of each set on the build's seeds; those tried before are not
/// run again.
fn runs_of(
    s: &Setup,
    opts: &Options,
    options: &ImproveOptions,
    sets: &[Vec<(String, Lever)>],
    baseline: &[Run],
    tried: &mut Tried,
) -> Result<Vec<Vec<Run>>, BoxError> {
    let mut new: Vec<(SetKey, &Vec<(String, Lever)>)> = Vec::new();
    for set in sets {
        let key = set_key(set);
        if !tried.runs.contains_key(&key) && !new.iter().any(|n| n.0 == key) {
            new.push((key, set));
        }
    }
    let variants: Vec<Variant> = new.iter().map(|n| pulled(s, n.1)).collect();
    run_paired(s, &variants, opts.seed, options.seeds, Some(baseline), &mut |i, _, with| {
        tried.runs.insert(new[i].0.clone(), with);
    })?;
    Ok(sets.iter().map(|set| tried.runs[&set_key(set)].clone()).collect())
}

/// A set with its runs on the build's seeds.
type Ran<'a> = (&'a [(String, Lever)], &'a [Run]);

/// Sets' runs on the seeds [`ImproveOptions::refine_seeds`] adds.
struct Checks {
    /// How many of the build's seeds count.
    first: usize,
    seed: u64,
    seeds: u32,
    runs: BTreeMap<SetKey, Vec<Run>>,
}

impl Checks {
    fn new(opts: &Options, options: &ImproveOptions) -> Self {
        let seed = opts.seed + u64::from(options.most_seeds()) + u64::from(options.confirm_seeds);
        Self {
            first: options.seeds as usize,
            seed,
            seeds: options.refine_seeds.saturating_sub(options.seeds),
            runs: BTreeMap::new(),
        }
    }

    /// Each set's runs on all the seeds: the build's, given with it, then the
    /// added ones, run where they have not yet.
    fn all<const N: usize>(&mut self, s: &Setup, sets: [Ran<'_>; N]) -> Result<[Vec<Run>; N], BoxError> {
        let mut new: Vec<(SetKey, Variant)> = Vec::new();
        for (set, _) in sets {
            let key = set_key(set);
            if !set.is_empty() && !self.runs.contains_key(&key) && !new.iter().any(|n| n.0 == key) {
                new.push((key, pulled(s, set)));
            }
        }
        let (keys, variants): (Vec<SetKey>, Vec<Variant>) = new.into_iter().unzip();
        // the empty set is the line as given
        let given = self.runs.get(&SetKey::new()).cloned();
        let given = run_paired(s, &variants, self.seed, self.seeds, given.as_deref(), &mut |i, _, with| {
            self.runs.insert(keys[i].clone(), with);
        })?;
        self.runs.insert(SetKey::new(), given);
        Ok(sets.map(|(set, first)| [&first[..self.first], &self.runs[&set_key(set)]].concat()))
    }
}

/// A change to a set: the index taken out, the lever put in.
type Change = (Option<usize>, Option<(String, Lever)>);

/// A trade to try: what it is hoped to gain, the change, the set after it.
type Trade = ((i8, f64), Change, Vec<(String, Lever)>);

/// `set` with a change; a lever put in takes the place of its own kind on
/// its type, else comes last.
fn changed(set: &[(String, Lever)], change: &Change) -> Vec<(String, Lever)> {
    let mut out = set.to_vec();
    match change {
        (Some(i), Some(new)) if set[*i].0 == new.0 && set[*i].1.same_kind(new.1) => out[*i] = new.clone(),
        (out_at, new) => {
            if let Some(i) = out_at {
                out.remove(*i);
            }
            out.extend(new.clone());
        }
    }
    out
}

/// Refines the greedy set, one change at a time. First what saves: a lever
/// taken out, or cut less deep for less cost, when the set is not clearly
/// worse for it, neither than before the change nor than the set last
/// gained (so small losses do not add up); the least loss first, each held
/// to the same on the `refine_seeds` before it is made. When none
/// is left, a lever traded for another or added, within the budget, when
/// that is clearly better: tried by what it gains alone less what the lever
/// it replaces loses, while that is above 0 (alone it mostly gains more
/// than on top of a set), the first clear one taken. Each lever at most once, no set twice.
#[allow(clippy::too_many_arguments)]
fn refine_set(
    s: &Setup,
    opts: &Options,
    options: &ImproveOptions,
    baseline: &[Run],
    gains: &[Gain],
    greedy: &[GreedyStep],
    confirmed: Option<&ConfirmedSet>,
    tried: &mut Tried,
) -> Result<Option<Refined>, BoxError> {
    let start = parts_of(&set_of(greedy));
    if options.refine == 0 || start.is_empty() {
        return Ok(None);
    }
    let objective = options.objective;
    let costed = !options.costs.is_empty();
    let cost = |set: &[(String, Lever)]| cost_of_parts(options, set);
    let first = runs_of(s, opts, options, std::slice::from_ref(&start), baseline, tried)?.remove(0);
    let clear: Vec<&Gain> = gains.iter().filter(|g| options.tries(g)).collect();
    let (mut set, mut current) = (start.clone(), first.clone());
    // the set last gained: what taking levers out is measured against too
    let (mut gained_set, mut gained) = (start.clone(), first.clone());
    let mut checks = Checks::new(opts, options);
    let mut seen = BTreeSet::from([set_key(&set)]);
    let mut steps: Vec<RefineStep> = Vec::new();
    let mut changes = 0;
    while changes < options.refine {
        let step = |change: &Change, to: &[(String, Lever)], with: &[Run], taken: bool| RefineStep {
            removed: change.0.map(|i| set[i].clone()),
            added: change.1.clone(),
            taken,
            cost: cost(to),
            gain: SetGain::new(baseline, &current, with.to_vec()),
            checked: None,
        };
        let mut less: Vec<Change> = (0..set.len()).map(|i| (Some(i), None)).collect();
        for (i, held) in set.iter().enumerate().filter(|_| costed) {
            let shallower = clear.iter().filter(|g| {
                g.type_id == held.0
                    && g.lever.same_kind(held.1)
                    && cost_of(&options.costs, &g.type_id, g.lever) < cost_of(&options.costs, &held.0, held.1)
            });
            less.extend(shallower.map(|g| (Some(i), Some((g.type_id.clone(), g.lever)))));
        }
        let sets: Vec<_> = less.iter().map(|c| changed(&set, c)).collect();
        let runs = runs_of(s, opts, options, &sets, baseline, tried)?;
        let loss: Vec<Merit> = runs.iter().map(|w| objective.better(&current, w)).collect();
        let mut savers: Vec<usize> = (0..less.len())
            .filter(|&i| !seen.contains(&set_key(&sets[i])))
            .filter(|&i| !loss[i].clear)
            .filter(|&i| !objective.better(&gained, &runs[i]).clear)
            .collect();
        savers.sort_by(|&a, &b| by_merit((loss[a].class, loss[a].value), (loss[b].class, loss[b].value)));
        let mut checked: Vec<Option<SetGain>> = vec![None; less.len()];
        let mut taken = None;
        for i in savers {
            if options.refine_seeds > 0 {
                let [given, before, last, with] =
                    checks.all(s, [(&[], baseline), (&set, &current), (&gained_set, &gained), (&sets[i], &runs[i])])?;
                let worse = objective.better(&before, &with).clear || objective.better(&last, &with).clear;
                checked[i] = Some(SetGain::new(&given, &before, with));
                if worse {
                    continue;
                }
            }
            taken = Some(i);
            break;
        }
        steps.extend(
            checked
                .into_iter()
                .enumerate()
                .map(|(i, checked)| RefineStep { checked, ..step(&less[i], &sets[i], &runs[i], taken == Some(i)) }),
        );
        if let Some(i) = taken {
            (set, current) = (sets[i].clone(), runs[i].clone());
        } else {
            // the first set.len() of `less` are the levers taken out
            let mut trades: Vec<Trade> = Vec::new();
            let mut met: BTreeSet<SetKey> = sets.iter().map(|x| set_key(x)).collect();
            // each lever once, as in the build
            let held = |g: &Gain| set.iter().any(|h| h.0 == g.type_id && h.1 == g.lever);
            for g in clear.iter().filter(|g| !held(g)) {
                let slot = set.iter().position(|h| h.0 == g.type_id && h.1.same_kind(g.lever));
                let new = (g.type_id.clone(), g.lever);
                let out: Vec<Option<usize>> = match slot {
                    Some(j) => vec![Some(j)],
                    None => std::iter::once(None).chain((0..set.len()).map(Some)).collect(),
                };
                for i in out {
                    if i.is_none() && set.len() >= options.greedy {
                        continue;
                    }
                    let change = (i, Some(new.clone()));
                    let to = changed(&set, &change);
                    let own = objective.of(g);
                    let hoped = own.value - i.map_or(0.0, |i| objective.in_unit(own.class, &current, &runs[i]));
                    let paid = !costed || options.budget.is_none_or(|b| cost(&to) <= b);
                    if hoped > 0.0 && paid && !seen.contains(&set_key(&to)) && met.insert(set_key(&to)) {
                        trades.push(((own.class, hoped), change, to));
                    }
                }
            }
            trades.sort_by(|a, b| by_merit(b.0, a.0));
            let batch = (crate::threads() / options.seeds as usize).max(1);
            let mut better = None;
            'all: for chunk in trades.chunks(batch) {
                let sets: Vec<_> = chunk.iter().map(|t| t.2.clone()).collect();
                for (t, with) in chunk.iter().zip(runs_of(s, opts, options, &sets, baseline, tried)?) {
                    let taken = objective.better(&with, &current).clear;
                    steps.push(step(&t.1, &t.2, &with, taken));
                    if taken {
                        better = Some((t.2.clone(), with));
                        break 'all;
                    }
                }
            }
            let Some(b) = better else { break };
            (set, current) = b;
            gained.clone_from(&current);
            gained_set.clone_from(&set);
        }
        changes += 1;
        seen.insert(set_key(&set));
        tried.kept.entry(set_key(&set)).or_insert_with(|| (set.clone(), current.clone()));
    }
    let later = match confirmed.and_then(|c| Some((&c.baseline, &c.steps.last()?.runs))) {
        Some((given, whole)) if set_key(&set) != set_key(&start) => {
            let seed = opts.seed + u64::from(options.most_seeds());
            let mut with = Vec::new();
            run_paired(s, &[pulled(s, &set)], seed, options.confirm_seeds, Some(given), &mut |_, _, w| with = w)?;
            Some(SetGain::new(given, whole, with))
        }
        _ => None,
    };
    let gain = SetGain::new(baseline, &first, current);
    Ok(Some(Refined { steps, cost: cost(&set), set, gain, confirmed: later }))
}

/// The line with these gains' levers pulled.
fn variant_of(s: &Setup, set: &[&Gain]) -> Variant {
    pulled(s, &set.iter().map(|g| (g.type_id.clone(), g.lever)).collect::<Vec<_>>())
}

#[cfg(test)]
mod tests {
    use super::{Merit, Objective, by_merit, level_interval};

    #[test]
    fn a_level_is_open_where_a_difference_is_unclear() {
        let of = |hours: [f64; 4], lots: [f64; 4]| level_interval(&hours.into_iter().zip(lots).collect::<Vec<_>>());
        // the same trade on every seed: a point
        assert_eq!(of([10.0; 4], [-40.0; 4]), Some((4.0, Some(4.0))));
        // both clear: both ends
        let (low, high) = of([9.0, 11.0, 10.0, 10.0], [-41.0, -39.0, -42.0, -38.0]).unwrap();
        assert!(3.0 < low && low < 4.0 && high.is_some_and(|h| 4.0 < h && h < 5.0));
        // hours unclear: no upper end; lots unclear: from 0; both: any worth
        let (low, high) = of([9.0, -7.0, 10.0, -8.0], [-41.0, -39.0, -42.0, -38.0]).unwrap();
        assert!(low > 0.0 && high.is_none());
        let (low, high) = of([9.0, 11.0, 10.0, 10.0], [-41.0, 39.0, -42.0, 38.0]).unwrap();
        assert!(low == 0.0 && high.is_some_and(|h| h > 0.15));
        assert_eq!(of([9.0, -7.0, 10.0, -8.0], [41.0, -39.0, -42.0, 38.0]), Some((0.0, None)));
        // no trade, or one seed: none
        assert_eq!(of([10.0; 4], [40.0; 4]), None);
        assert_eq!(level_interval(&[(10.0, -40.0)]), None);
    }

    #[test]
    fn lots_rank_before_hours_where_they_are_clear() {
        let of = |lots: (f64, f64), hours: (f64, f64)| {
            Objective::ShippedFirst.judge(Some((lots.0, Some(lots.1))), Some((hours.0, Some(hours.1))), None)
        };
        let key = |m: Merit| (m.class, m.value);
        let lots = of((10.0, 4.0), (-5.0, 1.0));
        let hours = of((2.0, 4.0), (30.0, 1.0));
        let unclear = of((2.0, 4.0), (1.0, 3.0));
        let fewer = of((-10.0, 4.0), (50.0, 1.0));
        assert!(lots.clear && hours.clear && !unclear.clear && !fewer.clear);
        assert_eq!([lots, hours, unclear, fewer].map(key), [(1, 10.0), (0, 30.0), (0, 1.0), (-1, -10.0)]);
        for w in [lots, hours, unclear, fewer].windows(2) {
            assert!(by_merit(key(w[0]), key(w[1])).is_gt());
        }
        // hours saved by fewer lots, though not clearly fewer, do not count
        let m = of((-2.0, 4.0), (30.0, 1.0));
        assert!(!m.clear && !m.ahead && m.class == 0);
        // the other objectives have one unit
        let both = (Some((10.0, Some(4.0))), Some((-5.0, Some(1.0))));
        assert_eq!(key(Objective::Shipped.judge(both.0, both.1, None)), (0, 10.0));
        assert_eq!(key(Objective::CycleTime.judge(both.0, both.1, None)), (0, -5.0));
    }
}
