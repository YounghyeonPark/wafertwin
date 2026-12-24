//! The release plan a line keeps up with ([`keep_up`], `wafertwin keep-up`):
//! every product's wafer starts scaled by one factor, the largest factor at
//! which the lots shipped in the last part of the horizon match the lots
//! released in it, so the WIP stops growing.

use std::collections::HashMap;
use std::path::Path;

use wafertwin_core::{EventKind, Name, Scenario};

use super::downtime::{Lever, with_base};
use super::{BoxError, Options, Setup, mean_of, setup};

/// How [`keep_up`] searches.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct KeepUp {
    /// Seeds per factor (`Options::seed` and the next ones).
    pub seeds: u32,
    /// Start of the window, hours (`None`: three quarters into the horizon).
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
    /// Lots shipped over the whole horizon.
    pub shipped_total: usize,
    /// Lots in the line at the window's start.
    pub wip_from: i64,
    /// Lots in the line at the end.
    pub wip_end: i64,
    /// Mean cycle time of the lots shipped in the window, hours.
    pub cycle_time_h: Option<f64>,
}

/// One factor tried by [`keep_up`].
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct RateTrial {
    /// The factor on every product's wafer starts.
    pub factor: f64,
    /// Its runs, by seed.
    pub runs: Vec<RateRun>,
    /// Window shipped / released (means over the seeds).
    pub ratio: f64,
    /// Whether `ratio >= 1 - slack`.
    pub keeps_up: bool,
}

impl RateTrial {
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
}

impl KeptUp {
    /// The trial of the factor found.
    #[must_use]
    pub fn best(&self) -> Option<&RateTrial> {
        let f = self.factor?;
        self.trials.iter().find(|t| t.factor == f)
    }
}

/// Searches the largest factor on every product's wafer starts (the line,
/// capacity plan and layout kept as the spec gives them) at which the lots
/// shipped from `from_h` to the horizon are at least `1 - slack` of those
/// released in that time: from `max_factor` down by `step` until one keeps
/// up, then by bisection to `tolerance`. `progress` sees each trial.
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
    let mut s = setup(spec, opts)?;
    with_base(&mut s, &search.base)?;
    let from_h = search.from_h.unwrap_or(0.75 * s.scenario.horizon_h);
    if !(from_h >= 0.0 && from_h < s.scenario.horizon_h) {
        return Err(format!("keep-up: the window must start before the horizon ({} h)", s.scenario.horizon_h).into());
    }
    let mut trials: Vec<RateTrial> = Vec::new();
    let mut tried = |f: f64, trials: &mut Vec<RateTrial>| -> Result<bool, BoxError> {
        if let Some(t) = trials.iter().find(|t| t.factor == f) {
            return Ok(t.keeps_up);
        }
        let runs = rate_runs(&s, opts.seed, search.seeds, f, from_h)?;
        let (rel, shp): (f64, f64) =
            runs.iter().fold((0.0, 0.0), |(a, b), r| (a + r.released as f64, b + r.shipped as f64));
        let ratio = if rel > 0.0 { shp / rel } else { 1.0 };
        let t = RateTrial { factor: f, runs, ratio, keeps_up: ratio >= 1.0 - search.slack };
        progress(&t);
        let k = t.keeps_up;
        trials.push(t);
        Ok(k)
    };
    // step down until a factor keeps up
    let mut hi = search.max_factor;
    if tried(hi, &mut trials)? {
        return Ok(KeptUp { from_h, trials, factor: Some(hi) });
    }
    let lo = loop {
        let f = (hi - search.step).max(search.min_factor);
        if tried(f, &mut trials)? {
            break f;
        }
        if f <= search.min_factor {
            return Ok(KeptUp { from_h, trials, factor: None });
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
    Ok(KeptUp { from_h, trials, factor: Some(lo) })
}

/// The runs of one factor on `seeds` seeds from `seed`, in parallel.
fn rate_runs(s: &Setup, seed: u64, seeds: u32, factor: f64, from_h: f64) -> Result<Vec<RateRun>, BoxError> {
    let mut products = s.fab.products.clone();
    for p in &mut products {
        p.wafer_starts_per_month *= factor;
    }
    let scenarios: Vec<Scenario> = (0..u64::from(seeds))
        .map(|k| {
            let mut sc = s.scenario.clone();
            sc.seed = seed + k;
            sc
        })
        .collect();
    let threads = crate::threads();
    let mut out = Vec::with_capacity(scenarios.len());
    for chunk in scenarios.chunks(threads) {
        let done: Vec<Result<RateRun, BoxError>> = std::thread::scope(|scope| {
            let handles: Vec<_> = chunk
                .iter()
                .map(|sc| {
                    let products = &products;
                    scope.spawn(move || {
                        let mut input = s.input(sc);
                        input.products = products;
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
    let mut released_at: HashMap<Name, f64> = HashMap::new();
    let (mut released, mut shipped, mut shipped_total) = (0usize, 0usize, 0usize);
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
                _ => {}
            }
        }
    })
    .map_err(|e| format!("simulation: {e}"))?;
    if !seen_from {
        wip_from = in_line;
    }
    let cycle_time_h = (shipped > 0).then_some(ct_sum / shipped as f64);
    Ok(RateRun { seed, released, shipped, shipped_total, wip_from, wip_end: in_line, cycle_time_h })
}
