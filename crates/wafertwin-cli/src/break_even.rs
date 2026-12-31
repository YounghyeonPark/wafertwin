//! How long a repair must take for the PMs to pay ([`break_even`],
//! `wafertwin break-even`): the line with an equipment type's PMs as given
//! against the one with fewer or none, at longer and shorter mean repair
//! times, paired by seed.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use wafertwin_core::{EquipmentType, FailureDist};
use wafertwin_equipment::mean_ttr_h;

use super::cases::{EquipmentCase, Verdict, check_cases, with_case};
use super::downtime::{Objective, Variant, run_paired};
use super::pm::{figure, scale_pm, tunable};
use super::{BoxError, Options, Run, clear_of, paired_difference, setup};

/// What [`break_even`] compares and searches.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct BreakEvenOptions {
    /// Equipment types (empty: every type in the line with failures and PMs
    /// by time or wafers).
    pub types: Vec<String>,
    /// All these types at once, their repair times scaled alike, instead of
    /// each on its own.
    pub together: bool,
    /// Factor on the PM intervals of the line with fewer PMs: 0 (default,
    /// no PMs; plans due on drift stay) or above 1.
    pub pm_factor: f64,
    /// Seeds per line and repair time (`Options::seed` and the next ones).
    pub seeds: u32,
    /// What decides which line is better (not [`Objective::ShippedFirst`],
    /// which is no single figure).
    pub objective: Objective,
    /// Longest and shortest repair time tried, as factors on the given one.
    pub max_factor: f64,
    /// See `max_factor`.
    pub min_factor: f64,
    /// Stop once the repair times tried around the break-even are within
    /// this share of each other.
    pub tolerance: f64,
    /// Other equipment to compare both lines with, at its own repair times
    /// (no search): [`BreakEven::verdict`] says whether the comparison comes
    /// out alike. Needs two seeds.
    pub cases: Vec<EquipmentCase>,
}

impl Default for BreakEvenOptions {
    fn default() -> Self {
        Self {
            types: Vec::new(),
            together: false,
            pm_factor: 0.0,
            seeds: 5,
            objective: Objective::default(),
            max_factor: 64.0,
            min_factor: 1.0 / 64.0,
            tolerance: 0.1,
            cases: Vec::new(),
        }
    }
}

impl BreakEvenOptions {
    /// Returns the value after `f` changed it (the type is `#[non_exhaustive]`).
    #[must_use]
    pub fn with(mut self, f: impl FnOnce(&mut Self)) -> Self {
        f(&mut self);
        self
    }

    fn check(&self) -> Result<(), BoxError> {
        self.objective.check()?;
        if self.objective == Objective::ShippedFirst {
            return Err("break-even needs one figure to compare by: not shipped-first".into());
        }
        if self.seeds == 0 {
            return Err("break-even needs at least one seed".into());
        }
        if !(self.pm_factor == 0.0 || self.pm_factor > 1.0 && self.pm_factor.is_finite()) {
            return Err("the PM factor must be 0 (no PMs) or above 1".into());
        }
        if !(self.max_factor >= 1.0 && self.max_factor.is_finite() && self.min_factor > 0.0 && self.min_factor <= 1.0) {
            return Err("the repair factors must have 0 < min <= 1 <= max".into());
        }
        if !(self.tolerance > 0.0 && self.tolerance.is_finite()) {
            return Err("the tolerance must be above 0".into());
        }
        check_cases(&self.cases, self.seeds)
    }
}

/// Both lines at one repair time.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct BreakEvenTrial {
    /// Factor on the mean repair time.
    pub factor: f64,
    /// The case it ran in (`None`: the equipment as given).
    pub case: Option<String>,
    /// What fewer PMs gain in the objective's figure (hours of cycle time
    /// saved, lots shipped more, or lots with [`Objective::Worth`]; paired
    /// by seed): below 0 the PMs pay. `None` when nothing shipped.
    pub gain: Option<f64>,
    /// Half-width of its 95 % interval (`None` with one seed).
    pub gain_ci95: Option<f64>,
    /// Lots shipped more with fewer PMs.
    pub shipped: f64,
    /// Half-width of its 95 % interval.
    pub shipped_ci95: Option<f64>,
    /// Hours of mean cycle time saved with fewer PMs.
    pub cycle_time_h: Option<f64>,
    /// Half-width of its 95 % interval.
    pub cycle_time_ci95: Option<f64>,
    /// The runs with the PMs as given, by seed.
    pub given: Vec<Run>,
    /// The runs with fewer PMs, by seed.
    pub fewer: Vec<Run>,
}

impl BreakEvenTrial {
    fn new(factor: f64, objective: Objective, given: Vec<Run>, fewer: Vec<Run>) -> Self {
        let gain = paired_difference(&fewer, &given, |r| figure(objective, r));
        let shipped = paired_difference(&given, &fewer, |r| Some(r.shipped as f64));
        let hours = paired_difference(&fewer, &given, |r| r.cycle_time_h);
        Self {
            factor,
            case: None,
            gain: gain.map(|g| g.0),
            gain_ci95: gain.and_then(|g| g.1),
            shipped: shipped.map_or(0.0, |g| g.0),
            shipped_ci95: shipped.and_then(|g| g.1),
            cycle_time_h: hours.map(|g| g.0),
            cycle_time_ci95: hours.and_then(|g| g.1),
            given,
            fewer,
        }
    }

    /// `Some(true)`: fewer PMs are better beyond the 95 % interval;
    /// `Some(false)`: the PMs as given are; `None`: not settled.
    #[must_use]
    pub fn fewer_pays(&self) -> Option<bool> {
        let g = self.gain?;
        clear_of(g, self.gain_ci95, 0.0).then_some(g > 0.0)
    }
}

/// Where the PMs start to pay, as a factor on the mean repair time.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub enum BreakEvenAt {
    /// Both lines are level here (on the mean over the seeds).
    Factor(f64),
    /// Fewer PMs are still better at this factor, the longest repair tried.
    Above(f64),
    /// The PMs are still better at this factor, the shortest repair tried:
    /// they pay for more than the repairs they save (scrap, drift).
    Below(f64),
    /// The PMs prevent nothing in the model (no wear-out, or they restore
    /// nothing): they pay at no repair time. Not simulated.
    Never,
}

/// What [`break_even`] found for one type (or the types together).
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct BreakEven {
    /// The equipment types.
    pub types: Vec<String>,
    /// Their mean repair times as given, hours (major failures weighted in,
    /// `wafertwin_equipment::mean_ttr_h`; the factors scale both kinds).
    pub mttr_h: Vec<f64>,
    /// Where the PMs start to pay.
    pub at: BreakEvenAt,
    /// The repair times tried, by factor.
    pub trials: Vec<BreakEvenTrial>,
    /// Both lines in each of `BreakEvenOptions::cases`, at the repair times
    /// the case has.
    pub cases: Vec<BreakEvenTrial>,
}

impl BreakEven {
    /// Whether fewer PMs are better (`Holds(true)`), or the PMs as given
    /// (`Holds(false)`), at the repair time as given and in every case.
    /// `None` without cases or when not simulated.
    #[must_use]
    pub fn verdict(&self) -> Option<Verdict> {
        let given = self.as_given().filter(|_| !self.cases.is_empty())?;
        Some(Verdict::of(std::iter::once(given).chain(&self.cases).map(BreakEvenTrial::fewer_pays)))
    }

    /// The factors tried around the break-even at which the seeds settle
    /// it: the longest repair up to which fewer PMs are clearly better, and
    /// the shortest from which the PMs clearly pay (`None`: at none tried).
    /// They are points tried, so the range is no narrower than their steps.
    #[must_use]
    pub fn clear_between(&self) -> (Option<f64>, Option<f64>) {
        let from = self.trials.iter().rposition(|t| t.fewer_pays() == Some(true));
        let to = self.trials.iter().position(|t| t.fewer_pays() == Some(false));
        // one after the other, unless the seeds contradict themselves
        match (from, to) {
            (Some(a), Some(b)) if a > b => (None, None),
            _ => (from.map(|i| self.trials[i].factor), to.map(|i| self.trials[i].factor)),
        }
    }

    /// The comparison at the repair time as given (`None` when not simulated).
    #[must_use]
    pub fn as_given(&self) -> Option<&BreakEvenTrial> {
        self.trials.iter().find(|t| t.factor == 1.0)
    }
}

/// The types searched as one, with what is known so far.
struct Case {
    types: Vec<String>,
    trials: Vec<BreakEvenTrial>,
    /// Longest repair at which fewer PMs are better, with the gain there.
    lo: Option<(f64, f64)>,
    /// Shortest at which they are not.
    hi: Option<(f64, f64)>,
    /// Nothing ships at the last repair time: no longer one is tried.
    over: bool,
}

impl Case {
    /// The next factor to try: outwards by 2, then the geometric mean, then
    /// outwards again until the seeds settle both sides.
    fn next(&self, o: &BreakEvenOptions) -> Option<f64> {
        if self.over {
            return None;
        }
        match (self.lo, self.hi) {
            (None, None) => Some(1.0),
            (Some((lo, _)), None) => (lo < o.max_factor).then(|| (lo * 2.0).min(o.max_factor)),
            (None, Some((hi, _))) => (hi > o.min_factor).then(|| (hi / 2.0).max(o.min_factor)),
            (Some((lo, _)), Some((hi, _))) => {
                (hi > lo * (1.0 + o.tolerance)).then(|| (lo * hi).sqrt()).or_else(|| self.outwards(o, lo, hi))
            }
        }
    }

    /// With the break-even found: the next longer repair while the PMs are
    /// clearly better at none tried, then the next shorter one while fewer
    /// are, up to 4 times (down to a quarter of) the repairs around it.
    fn outwards(&self, o: &BreakEvenOptions, lo: f64, hi: f64) -> Option<f64> {
        if o.seeds < 2 {
            return None;
        }
        let settled = |side: bool| self.trials.iter().any(|t| t.fewer_pays() == Some(side));
        let most = self.trials.iter().map(|t| t.factor).fold(1.0, f64::max);
        let least = self.trials.iter().map(|t| t.factor).fold(1.0, f64::min);
        let (top, bottom) = ((4.0 * hi).min(o.max_factor), (lo / 4.0).max(o.min_factor));
        if !settled(false) && most < top {
            return Some((most * 2.0).min(top));
        }
        (!settled(true) && least > bottom).then(|| (least / 2.0).max(bottom))
    }

    fn push(&mut self, t: BreakEvenTrial) {
        // a step outwards leaves the break-even found as it is
        let found = matches!((self.lo, self.hi), (Some((lo, _)), Some((hi, _))) if t.factor < lo || t.factor > hi);
        match t.gain {
            _ if found => self.over = t.gain.is_none(),
            Some(g) if g >= 0.0 => self.lo = Some((t.factor, g)),
            Some(g) => self.hi = Some((t.factor, g)),
            None => self.over = true,
        }
        self.trials.push(t);
    }

    /// Between the two factors around it, linear in the gain.
    fn at(&self) -> Result<BreakEvenAt, BoxError> {
        match (self.lo, self.hi) {
            (Some((lo, a)), Some((hi, b))) => Ok(BreakEvenAt::Factor(lo + (hi - lo) * a / (a - b))),
            (Some((lo, _)), None) => Ok(BreakEvenAt::Above(lo)),
            (None, Some((hi, _))) => Ok(BreakEvenAt::Below(hi)),
            (None, None) => Err(format!("{}: nothing ships to compare by", self.types.join("+")).into()),
        }
    }
}

/// Whether the PMs that go could prevent anything: failures of a tool that
/// wears out by restoring it, or what its drift and monitoring lead to.
fn prevents(eq: &EquipmentType) -> bool {
    let restores = eq.pm.iter().any(|m| (m.every_h.is_some() || m.every_wafers.is_some()) && m.restored_share() > 0.0);
    let wears = eq.failure_dist == FailureDist::Weibull && eq.weibull_shape > 1.0;
    let damages = eq.major_failure.as_ref().is_some_and(|m| m.from_age_h > 0.0);
    ((wears || damages) && restores) || eq.drift.is_some() || eq.monitoring.is_some()
}

fn fails(eq: &EquipmentType) -> bool {
    eq.models().any(|e| e.mtbf_h.is_some_and(|h| h > 0.0) && e.mttr_h.is_some_and(|h| h > 0.0))
}

/// Finds, for each equipment type, how long its repairs must take on
/// average for its PMs to pay: at a repair time the line runs on the same
/// seeds with the PMs as given and with fewer (`pm_factor`), and the search
/// doubles (or halves) the repair time from the given one until the better
/// line changes, then narrows it down, and steps outwards again while the
/// seeds leave a side unsettled (up to 4 times the break-even; [`BreakEven::clear_between`]). A longer repair costs both lines,
/// the one that fails more often the most. Types whose PMs prevent nothing
/// in the model are reported without a run ([`BreakEvenAt::Never`]). The
/// answer holds for the failure model given, and the objective: a line
/// overloaded by long repairs is better compared by lots shipped.
/// In each of `options.cases` both lines run once more, at that case's
/// repair times. `progress` sees the types and each trial as it ends. The longest
/// break-evens come first.
pub fn break_even(
    spec: &Path,
    opts: &Options,
    options: &BreakEvenOptions,
    progress: &mut dyn FnMut(&[String], &BreakEvenTrial),
) -> Result<Vec<BreakEven>, BoxError> {
    options.check()?;
    let s = setup(spec, opts)?;
    if !opts.failures {
        return Err("break-even needs failures".into());
    }
    let placed: BTreeSet<&str> = s.line.placements.iter().map(|p| p.tool_group.as_str()).collect();
    let in_line: BTreeSet<&str> =
        s.groups.iter().filter(|g| placed.contains(g.id.as_str())).map(|g| g.equipment_type.as_str()).collect();
    let mut types: Vec<String> = Vec::new();
    for t in &options.types {
        let eq = in_line.get(t.as_str()).and_then(|t| s.fab.equipment.get(*t));
        let eq = eq.ok_or_else(|| format!("{t}: not an equipment type in the line"))?;
        if !fails(eq) || !tunable(eq) {
            return Err(format!("{t}: has no failures or no PMs by time or wafers").into());
        }
        if !types.contains(t) {
            types.push(t.clone());
        }
    }
    if options.types.is_empty() {
        types.extend(
            in_line
                .iter()
                .filter(|t| s.fab.equipment.get(**t).is_some_and(|e| fails(e) && tunable(e)))
                .map(|t| (*t).to_string()),
        );
        if types.is_empty() {
            return Err("no equipment type in the line has both failures and PMs by time or wafers".into());
        }
    }
    let sets: Vec<Vec<String>> =
        if options.together { vec![types] } else { types.into_iter().map(|t| vec![t]).collect() };
    let worlds: Vec<BTreeMap<String, EquipmentType>> =
        options.cases.iter().map(|c| with_case(&s.fab.equipment, c)).collect::<Result<_, _>>()?;
    let (sets, idle): (Vec<_>, Vec<_>) = sets.into_iter().partition(|set| {
        set.iter()
            .any(|t| std::iter::once(&s.fab.equipment).chain(&worlds).any(|eq| eq[t].models().any(|e| prevents(&e))))
    });
    // the spec's equipment with the case's repairs and, if `fewer`, its PMs scaled
    type Equipment = BTreeMap<String, EquipmentType>;
    let changed = |of: &Equipment, types: &[String], factor: f64, fewer: bool| -> Result<Equipment, BoxError> {
        let mut all = of.clone();
        for t in types {
            let mut eq = all[t].clone();
            if fewer {
                eq = scale_pm(&eq, options.pm_factor).ok_or_else(|| format!("{t}: a PM would outlast its interval"))?;
            }
            eq.scale_repairs(factor);
            all.insert(t.clone(), eq);
        }
        Ok(all)
    };
    let equipment = |types: &[String], factor, fewer| changed(&s.fab.equipment, types, factor, fewer);
    let mut cases: Vec<Case> =
        sets.into_iter().map(|types| Case { types, trials: Vec::new(), lo: None, hi: None, over: false }).collect();
    // every open case's next repair time at once; the PMs as given at the
    // given repair time are the line as it is, the same for all
    let mut baseline: Option<Vec<Run>> = None;
    loop {
        let round: Vec<(usize, f64)> =
            cases.iter().enumerate().filter_map(|(i, c)| c.next(options).map(|f| (i, f))).collect();
        if round.is_empty() {
            break;
        }
        let first = baseline.is_none();
        let mut variants = Vec::new();
        for &(i, f) in &round {
            if !first {
                variants.push(Variant::new(equipment(&cases[i].types, f, false)?));
            }
            variants.push(Variant::new(equipment(&cases[i].types, f, true)?));
        }
        let mut held: Option<Vec<Run>> = None;
        let mut at = round.iter();
        let runs = run_paired(&s, &variants, opts.seed, options.seeds, baseline.as_deref(), &mut |_, as_is, runs| {
            let given = if first {
                as_is.to_vec()
            } else if let Some(g) = held.take() {
                g
            } else {
                held = Some(runs);
                return;
            };
            let Some(&(i, f)) = at.next() else { return };
            let trial = BreakEvenTrial::new(f, options.objective, given, runs);
            progress(&cases[i].types, &trial);
            cases[i].push(trial);
        })?;
        baseline = Some(runs);
    }
    // each case's line as given, then without the PMs of each set
    let mut also: Vec<Vec<BreakEvenTrial>> = vec![Vec::new(); cases.len()];
    if !cases.is_empty() {
        let mut variants = Vec::new();
        for eq in &worlds {
            variants.push(Variant::new(eq.clone()));
            for c in &cases {
                variants.push(Variant::new(changed(eq, &c.types, 1.0, true)?));
            }
        }
        if !variants.is_empty() {
            let mut held: Vec<Run> = Vec::new();
            run_paired(&s, &variants, opts.seed, options.seeds, baseline.as_deref(), &mut |v, _, runs| {
                let (world, k) = (v / (cases.len() + 1), v % (cases.len() + 1));
                if k == 0 {
                    held = runs;
                    return;
                }
                let mut trial = BreakEvenTrial::new(1.0, options.objective, held.clone(), runs);
                trial.case = Some(options.cases[world].0.clone());
                progress(&cases[k - 1].types, &trial);
                also[k - 1].push(trial);
            })?;
        }
    }
    let mttr = |types: &[String]| types.iter().filter_map(|t| mean_ttr_h(&s.fab.equipment[t])).collect::<Vec<_>>();
    let mut found = Vec::new();
    for (mut c, cases) in cases.into_iter().zip(also) {
        let at = c.at()?;
        c.trials.sort_by(|a, b| a.factor.total_cmp(&b.factor));
        found.push(BreakEven { mttr_h: mttr(&c.types), types: c.types, at, trials: c.trials, cases });
    }
    let key = |b: &BreakEven| match b.at {
        BreakEvenAt::Never => (0, 0.0),
        BreakEvenAt::Above(f) => (1, -f),
        BreakEvenAt::Factor(f) => (2, -f),
        BreakEvenAt::Below(f) => (3, -f),
    };
    found.extend(idle.into_iter().map(|types| BreakEven {
        mttr_h: mttr(&types),
        types,
        at: BreakEvenAt::Never,
        trials: Vec::new(),
        cases: Vec::new(),
    }));
    found.sort_by(|a, b| {
        let (x, y) = (key(a), key(b));
        x.0.cmp(&y.0).then(x.1.total_cmp(&y.1)).then_with(|| a.types.cmp(&b.types))
    });
    Ok(found)
}
