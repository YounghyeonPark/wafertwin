//! The release plan a line keeps up with ([`keep_up`], `wafertwin keep-up`):
//! every product's wafer starts scaled by one factor, the largest factor at
//! which the lots shipped in the last part of the horizon match the lots
//! released in it, so the WIP stops growing.

use std::collections::HashMap;
use std::path::Path;

use wafertwin_core::{EventKind, Name};

use super::downtime::{Lever, with_base};
use super::{BoxError, Options, Setup, clear_of, mean_of, setup, t95};

/// How [`keep_up`] searches.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct KeepUp {
    /// Seeds per factor (`Options::seed` and the next ones).
    pub seeds: u32,
    /// Above `seeds`: while the 95 % interval of a factor's ratio holds
    /// `1 - slack`, it gets `seeds` more seeds, up to this many (then the
    /// mean decides).
    pub max_seeds: u32,
    /// Later seeds, unseen by the search, on which the factor found and the
    /// one that clearly keeps up run once more (0: none, else at least 2).
    pub confirm_seeds: u32,
    /// Start of the window, hours (`None`: half the horizon).
    pub from_h: Option<f64>,
    /// A factor keeps up when the window ships at least `1 - slack` of
    /// what it releases (means over the seeds).
    pub slack: f64,
    /// Step down from the largest factor until one keeps up.
    pub step: f64,
    /// Bisect until the bracket is narrower than this.
    pub tolerance: f64,
    /// The largest factor tried (1: the spec's plan).
    pub max_factor: f64,
    /// The smallest factor tried; below it the search gives up.
    pub min_factor: f64,
    /// Levers pulled on the line first (as `ImproveOptions::base`).
    pub base: Vec<(String, Lever)>,
}

impl Default for KeepUp {
    fn default() -> Self {
        Self {
            seeds: 3,
            max_seeds: 0,
            confirm_seeds: 0,
            from_h: None,
            slack: 0.005,
            step: 0.05,
            tolerance: 0.01,
            max_factor: 1.0,
            min_factor: 0.5,
            base: Vec::new(),
        }
    }
}

impl KeepUp {
    /// Returns the value after `f` changed it (the type is `#[non_exhaustive]`).
    #[must_use]
    pub fn with(mut self, f: impl FnOnce(&mut Self)) -> Self {
        f(&mut self);
        self
    }
}

/// One run of a factor: what the window released and shipped.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct RateRun {
    /// The scenario seed.
    pub seed: u64,
    /// Lots released in the window.
    pub released: usize,
    /// Lots shipped in the window.
    pub shipped: usize,
    /// Lots scrapped in the window (`EquipmentType::scrap_on_failure`).
    pub scrapped: usize,
    /// Lots shipped over the whole horizon.
    pub shipped_total: usize,
    /// Lots in the line at the window's start.
    pub wip_from: i64,
    /// Lots in the line at the end.
    pub wip_end: i64,
    /// Mean cycle time of the lots shipped in the window, hours.
    pub cycle_time_h: Option<f64>,
    /// Tool failures in the window.
    pub failures: usize,
    /// Of those, the ones that damaged the tool (`EquipmentType::major_failure`).
    pub major_failures: usize,
    /// Tool-hours in PMs and maintenances (state PM) in the window.
    pub pm_h: f64,
    /// Tool-hours under repair (state DOWN) in the window.
    pub down_h: f64,
}

/// One factor tried by [`keep_up`].
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct RateTrial {
    /// The factor on every product's wafer starts.
    pub factor: f64,
    /// Its runs, by seed.
    pub runs: Vec<RateRun>,
    /// Window shipped / released less scrapped (means over the seeds): lots
    /// lost to failures do not count as a line falling behind.
    pub ratio: f64,
    /// Half-width of the ratio's 95 % interval over the seeds (Student t on
    /// each seed's shipped minus `ratio` x released; `None` with one seed).
    pub ci95: Option<f64>,
    /// Whether `ratio >= 1 - slack`.
    pub keeps_up: bool,
    /// Whether the 95 % interval leaves `1 - slack` out, so that other seeds
    /// would hardly change `keeps_up`.
    pub clear: bool,
}

impl RateTrial {
    pub(crate) fn of(factor: f64, runs: Vec<RateRun>, slack: f64) -> Self {
        let (ratio, ci95) = ratio_ci(&runs);
        let least = 1.0 - slack;
        Self { factor, runs, ratio, ci95, keeps_up: ratio >= least, clear: clear_of(ratio, ci95, least) }
    }

    /// Mean lots released in the window.
    #[must_use]
    pub fn released(&self) -> f64 {
        self.runs.iter().map(|r| r.released as f64).sum::<f64>() / self.runs.len() as f64
    }

    /// Mean lots shipped in the window.
    #[must_use]
    pub fn shipped(&self) -> f64 {
        self.runs.iter().map(|r| r.shipped as f64).sum::<f64>() / self.runs.len() as f64
    }

    /// Mean lots shipped over the whole horizon.
    #[must_use]
    pub fn shipped_total(&self) -> f64 {
        self.runs.iter().map(|r| r.shipped_total as f64).sum::<f64>() / self.runs.len() as f64
    }

    /// Mean WIP growth over the window (end minus start).
    #[must_use]
    pub fn wip_growth(&self) -> f64 {
        self.runs.iter().map(|r| (r.wip_end - r.wip_from) as f64).sum::<f64>() / self.runs.len() as f64
    }

    /// Mean lots scrapped in the window.
    #[must_use]
    pub fn scrapped(&self) -> f64 {
        self.runs.iter().map(|r| r.scrapped as f64).sum::<f64>() / self.runs.len() as f64
    }

    /// Mean tool failures in the window.
    #[must_use]
    pub fn failures(&self) -> f64 {
        self.runs.iter().map(|r| r.failures as f64).sum::<f64>() / self.runs.len() as f64
    }

    /// Mean failures in the window that damaged the tool.
    #[must_use]
    pub fn major_failures(&self) -> f64 {
        self.runs.iter().map(|r| r.major_failures as f64).sum::<f64>() / self.runs.len() as f64
    }

    /// Mean tool-hours in PMs in the window.
    #[must_use]
    pub fn pm_h(&self) -> f64 {
        self.runs.iter().map(|r| r.pm_h).sum::<f64>() / self.runs.len() as f64
    }

    /// Mean tool-hours under repair in the window.
    #[must_use]
    pub fn down_h(&self) -> f64 {
        self.runs.iter().map(|r| r.down_h).sum::<f64>() / self.runs.len() as f64
    }

    /// Mean cycle time of the window's lots, hours.
    #[must_use]
    pub fn cycle_time_h(&self) -> Option<f64> {
        mean_of(self.runs.iter().map(|r| r.cycle_time_h))
    }
}

/// What [`keep_up`] found.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct KeptUp {
    /// The window's start, hours.
    pub from_h: f64,
    /// The trials, in the order run.
    pub trials: Vec<RateTrial>,
    /// The largest factor tried that keeps up (`None`: not even `min_factor`).
    pub factor: Option<f64>,
    /// `factor` and [`KeptUp::clearly_kept`] (once if they are the same) on
    /// `confirm_seeds` later seeds, largest first.
    pub confirmed: Vec<RateTrial>,
}

impl KeptUp {
    /// The trial of the factor found.
    #[must_use]
    pub fn best(&self) -> Option<&RateTrial> {
        let f = self.factor?;
        self.trials.iter().find(|t| t.factor == f)
    }

    /// The largest factor tried that keeps up by more than its 95 %
    /// interval, below every factor that clearly does not: the plan to rely
    /// on (`None`: no trial is that clear).
    #[must_use]
    pub fn clearly_kept(&self) -> Option<f64> {
        let over = self.clearly_over().unwrap_or(f64::INFINITY);
        let kept = self.trials.iter().filter(|t| t.clear && t.keeps_up && t.factor < over);
        kept.map(|t| t.factor).max_by(f64::total_cmp)
    }

    /// The largest factor that keeps up by more than its 95 % interval on
    /// the later seeds, too: a fixed number of seeds the search did not
    /// choose on, so chance passes one that does not keep up in at most 5 %
    /// of searches (`None`: neither does, or no `confirm_seeds`).
    #[must_use]
    pub fn confirmed_kept(&self) -> Option<f64> {
        self.confirmed.iter().filter(|t| t.clear && t.keeps_up).map(|t| t.factor).max_by(f64::total_cmp)
    }

    /// The smallest factor tried that falls short by more than its 95 %
    /// interval (`None`: no trial does).
    #[must_use]
    pub fn clearly_over(&self) -> Option<f64> {
        self.trials.iter().filter(|t| t.clear && !t.keeps_up).map(|t| t.factor).min_by(f64::total_cmp)
    }
}

/// Lots shipped per lot released over all runs, and the half-width of its
/// 95 % interval: a ratio estimator, its error from the spread of each run's
/// `shipped - ratio x released`.
fn ratio_ci(runs: &[RateRun]) -> (f64, Option<f64>) {
    let to_ship = |r: &RateRun| r.released as f64 - r.scrapped as f64;
    let (rel, shp) = runs.iter().fold((0.0, 0.0), |(a, b), r| (a + to_ship(r), b + r.shipped as f64));
    if rel <= 0.0 {
        return (1.0, None);
    }
    let (ratio, n) = (shp / rel, runs.len());
    let hw = (n >= 2).then(|| {
        let var = runs
            .iter()
            .map(|r| {
                let d = r.shipped as f64 - ratio * to_ship(r);
                d * d
            })
            .sum::<f64>()
            / (n - 1) as f64;
        t95(n - 1) * (var / n as f64).sqrt() / (rel / n as f64)
    });
    (ratio, hw)
}

/// Searches the largest factor on every product's wafer starts (the line,
/// capacity plan and layout kept as the spec gives them) at which the lots
/// shipped from `from_h` to the horizon are at least `1 - slack` of those
/// released in that time: from `max_factor` down by `step` until one keeps
/// up, then by bisection to `tolerance`. A factor whose 95 % interval holds
/// `1 - slack` gets more seeds, up to `max_seeds`. With `confirm_seeds` the factor found and the one that clearly
/// keeps up run again on seeds after all of the search's. `progress` sees
/// each trial of the search.
pub fn keep_up(
    spec: &Path,
    opts: &Options,
    search: &KeepUp,
    progress: &mut dyn FnMut(&RateTrial),
) -> Result<KeptUp, BoxError> {
    if search.seeds == 0 {
        return Err("keep-up needs at least one seed".into());
    }
    let ok = |x: f64| x.is_finite() && x > 0.0;
    if !(ok(search.step) && ok(search.tolerance) && ok(search.min_factor) && search.max_factor >= search.min_factor) {
        return Err("keep-up needs positive step, tolerance and factors, min <= max".into());
    }
    if !(0.0..1.0).contains(&search.slack) {
        return Err("keep-up: slack must be in [0, 1)".into());
    }
    if search.confirm_seeds == 1 {
        return Err("keep-up: one confirming seed gives no interval, take at least 2".into());
    }
    let mut s = setup(spec, opts)?;
    with_base(&mut s, &search.base)?;
    let from_h = search.from_h.unwrap_or(0.5 * s.scenario.horizon_h);
    if !(from_h >= 0.0 && from_h < s.scenario.horizon_h) {
        return Err(format!("keep-up: the window must start before the horizon ({} h)", s.scenario.horizon_h).into());
    }
    let (trials, factor) = search_factor(&s, opts.seed, search, from_h, progress)?;
    let mut k = KeptUp { from_h, trials, factor, confirmed: Vec::new() };
    if search.confirm_seeds > 0 {
        let seed = opts.seed + u64::from(search.seeds.max(search.max_seeds));
        let clear = k.clearly_kept().filter(|&f| Some(f) != k.factor);
        let mut factors: Vec<f64> = k.factor.into_iter().chain(clear).collect();
        factors.sort_by(|a, b| b.total_cmp(a));
        for f in factors {
            k.confirmed.push(RateTrial::of(f, rate_runs(&s, seed, search.confirm_seeds, f, from_h)?, search.slack));
        }
    }
    Ok(k)
}

/// The search of [`keep_up`]: its trials and the factor found.
fn search_factor(
    s: &Setup,
    seed: u64,
    search: &KeepUp,
    from_h: f64,
    progress: &mut dyn FnMut(&RateTrial),
) -> Result<(Vec<RateTrial>, Option<f64>), BoxError> {
    let mut trials: Vec<RateTrial> = Vec::new();
    let mut tried = |f: f64, trials: &mut Vec<RateTrial>| -> Result<bool, BoxError> {
        if let Some(t) = trials.iter().find(|t| t.factor == f) {
            return Ok(t.keeps_up);
        }
        let mut t = RateTrial::of(f, rate_runs(s, seed, search.seeds, f, from_h)?, search.slack);
        while !t.clear && (t.runs.len() as u32) < search.max_seeds {
            let n = t.runs.len() as u32;
            let more = search.seeds.min(search.max_seeds - n);
            let mut runs = t.runs;
            runs.extend(rate_runs(s, seed + u64::from(n), more, f, from_h)?);
            t = RateTrial::of(f, runs, search.slack);
        }
        progress(&t);
        let k = t.keeps_up;
        trials.push(t);
        Ok(k)
    };
    // step down until a factor keeps up
    let mut hi = search.max_factor;
    if tried(hi, &mut trials)? {
        return Ok((trials, Some(hi)));
    }
    let lo = loop {
        let f = (hi - search.step).max(search.min_factor);
        if tried(f, &mut trials)? {
            break f;
        }
        if f <= search.min_factor {
            return Ok((trials, None));
        }
        hi = f;
    };
    let mut lo = lo;
    while hi - lo > search.tolerance {
        let mid = 0.5 * (lo + hi);
        if tried(mid, &mut trials)? {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    Ok((trials, Some(lo)))
}

/// The runs of one factor on `seeds` seeds from `seed`, in parallel.
fn rate_runs(s: &Setup, seed: u64, seeds: u32, factor: f64, from_h: f64) -> Result<Vec<RateRun>, BoxError> {
    let jobs: Vec<(f64, u64)> = (0..u64::from(seeds)).map(|k| (factor, seed + k)).collect();
    rate_jobs(s, &jobs, from_h)
}

/// One run per (factor, seed), in parallel, in the order of `jobs`.
pub(crate) fn rate_jobs(s: &Setup, jobs: &[(f64, u64)], from_h: f64) -> Result<Vec<RateRun>, BoxError> {
    let mut out = Vec::with_capacity(jobs.len());
    for chunk in jobs.chunks(crate::threads()) {
        let done: Vec<Result<RateRun, BoxError>> = std::thread::scope(|scope| {
            let handles: Vec<_> = chunk
                .iter()
                .map(|&(factor, seed)| {
                    scope.spawn(move || {
                        let mut products = s.fab.products.clone();
                        for p in &mut products {
                            p.wafer_starts_per_month *= factor;
                        }
                        let mut scenario = s.scenario.clone();
                        scenario.seed = seed;
                        let mut input = s.input(&scenario);
                        input.products = &products;
                        rate_run(s, input, from_h * 60.0)
                    })
                })
                .collect();
            handles.into_iter().map(|h| h.join().expect("simulation thread panicked")).collect()
        });
        for r in done {
            out.push(r?);
        }
    }
    Ok(out)
}

/// One run: counts from the event stream, nothing kept but the release
/// times of the lots in the line.
fn rate_run(s: &Setup, input: wafertwin_sim::SimInput<'_>, from_t: f64) -> Result<RateRun, BoxError> {
    let seed = input.scenario.seed;
    let end_t = input.scenario.horizon_h * 60.0;
    // tools in state PM or DOWN: whether it is a PM, and since when
    let mut stopped: HashMap<Name, (bool, f64)> = HashMap::new();
    let (mut failures, mut major_failures, mut pm_min, mut down_min) = (0usize, 0usize, 0.0, 0.0);
    let mut stop_ends = |(pm, since): (bool, f64), t: f64| {
        let min = (t.min(end_t) - since.max(from_t)).max(0.0);
        *(if pm { &mut pm_min } else { &mut down_min }) += min;
    };
    let mut released_at: HashMap<Name, f64> = HashMap::new();
    let (mut released, mut shipped, mut scrapped, mut shipped_total) = (0usize, 0usize, 0usize, 0usize);
    let (mut in_line, mut wip_from, mut seen_from) = (0i64, 0i64, false);
    let mut ct_sum = 0.0;
    wafertwin_sim::run_with(input, &s.registry, &mut |batch| {
        for e in batch.drain(..) {
            if !seen_from && e.t >= from_t {
                wip_from = in_line;
                seen_from = true;
            }
            match e.kind {
                EventKind::LotRelease => {
                    in_line += 1;
                    if e.t >= from_t {
                        released += 1;
                    }
                    if let Some(id) = &e.lot_id {
                        released_at.insert(id.clone(), e.t);
                    }
                }
                EventKind::LotShip => {
                    in_line -= 1;
                    shipped_total += 1;
                    let start = e.lot_id.as_ref().and_then(|id| released_at.remove(id));
                    if e.t >= from_t {
                        shipped += 1;
                        if let Some(t0) = start {
                            ct_sum += (e.t - t0) / 60.0;
                        }
                    }
                }
                EventKind::LotScrap => {
                    in_line -= 1;
                    scrapped += usize::from(e.t >= from_t);
                    if let Some(id) = &e.lot_id {
                        released_at.remove(id);
                    }
                }
                EventKind::Failure if e.t >= from_t => {
                    failures += 1;
                    major_failures += usize::from(e.value.is_some());
                }
                EventKind::ToolState => {
                    let Some(tool) = &e.tool_id else { continue };
                    if let Some(stop) = stopped.remove(tool) {
                        stop_ends(stop, e.t);
                    }
                    if let Some(state @ ("PM" | "DOWN")) = e.state.as_deref() {
                        stopped.insert(tool.clone(), (state == "PM", e.t));
                    }
                }
                _ => {}
            }
        }
    })
    .map_err(|e| format!("simulation: {e}"))?;
    if !seen_from {
        wip_from = in_line;
    }
    // in the order of the tools: the sum must not depend on the map's order
    let mut open: Vec<_> = stopped.into_iter().collect();
    open.sort_by(|a, b| a.0.cmp(&b.0));
    for (_, stop) in open {
        stop_ends(stop, end_t);
    }
    let cycle_time_h = (shipped > 0).then_some(ct_sum / shipped as f64);
    Ok(RateRun {
        seed,
        released,
        shipped,
        scrapped,
        shipped_total,
        wip_from,
        wip_end: in_line,
        cycle_time_h,
        failures,
        major_failures,
        pm_h: pm_min / 60.0,
        down_h: down_min / 60.0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(released: usize, shipped: usize) -> RateRun {
        let (wip_from, wip_end) = (0, released as i64 - shipped as i64);
        RateRun {
            seed: 0,
            released,
            shipped,
            scrapped: 0,
            shipped_total: shipped,
            wip_from,
            wip_end,
            cycle_time_h: None,
            failures: 0,
            major_failures: 0,
            pm_h: 0.0,
            down_h: 0.0,
        }
    }

    #[test]
    fn the_interval_of_the_ratio_comes_from_the_spread_over_the_seeds() {
        // same releases: the interval of the mean of shipped / released
        let t = RateTrial::of(1.0, vec![run(100, 90), run(100, 94), run(100, 98)], 0.005);
        assert!((t.ratio - 0.94).abs() < 1e-12);
        // sd 0.04, t(2) = 4.303
        assert!((t.ci95.unwrap() - 4.303 * 0.04 / 3f64.sqrt()).abs() < 1e-4, "{:?}", t.ci95);
        assert!(!t.keeps_up && !t.clear);
        // runs that ship the same share of different releases have no spread
        let t = RateTrial::of(1.0, vec![run(100, 90), run(200, 180)], 0.005);
        assert!(t.ci95.unwrap() < 1e-12 && t.clear && !t.keeps_up);
        // one run or no release: no interval, never clear
        assert!(!RateTrial::of(1.0, vec![run(100, 10)], 0.005).clear);
        let none = RateTrial::of(1.0, vec![run(0, 0), run(0, 0)], 0.005);
        assert_eq!((none.ratio, none.ci95, none.keeps_up, none.clear), (1.0, None, true, false));
    }

    #[test]
    fn only_clear_trials_bound_the_plan_to_rely_on() {
        let good = |f| RateTrial::of(f, vec![run(100, 100), run(100, 101)], 0.2);
        let bad = |f| RateTrial::of(f, vec![run(100, 60), run(100, 61)], 0.2);
        let unclear = |f| RateTrial::of(f, vec![run(100, 70), run(100, 98)], 0.2);
        let k = KeptUp {
            from_h: 0.0,
            trials: vec![bad(1.0), unclear(0.95), good(0.9)],
            factor: Some(0.95),
            confirmed: vec![],
        };
        assert_eq!((k.clearly_kept(), k.clearly_over()), (Some(0.9), Some(1.0)));
        let k = KeptUp { from_h: 0.0, trials: vec![unclear(1.0)], factor: Some(1.0), confirmed: vec![] };
        assert_eq!((k.clearly_kept(), k.clearly_over()), (None, None));
    }
}
