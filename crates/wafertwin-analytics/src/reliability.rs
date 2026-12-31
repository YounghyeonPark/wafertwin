//! Failure models fitted to an event stream: Weibull time to failure with
//! imperfect PM by virtual age (Kijima type I), as the simulator draws them.
//!
//! Each tool's history is cut into stretches of its failure clock: from the
//! tool's first event, a repair or the end of a maintenance to a failure
//! (observed) or to the start of a maintenance or the end of the stream
//! (censored). A repair and a maintenance after a condition alarm
//! (`predictive_maintenance`) leave the tool as good as new (age 0); any
//! other PM leaves `1 - r` of the age it found, `r` = restoration. The
//! clock stands still during a PM, or runs through it ([`PmClock::Runs`]:
//! the simulator's PMs that restore nothing). A failure shown at the end
//! of a PM was due somewhere in it: it counts as failed between the ages
//! at the PM's start and end (interval-censored). Where one log carries
//! another on, a stretch is cut in two and the second starts at the age the
//! first ended with. Shape `k`, scale and `r`
//! are fitted by maximum likelihood; the scale is profiled out (in closed
//! form without such failures), `k` and `r` are searched. The 95 %
//! intervals are profile-likelihood ones.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use wafertwin_core::SimEvent;
use wafertwin_numeric::math::{erfc, exp, expm1, ln, pow};
use wafertwin_numeric::{PyRandom, py_round};

use crate::AnalyticsError;
use crate::logs::{FailureLog, LogAgreement, LogShare, Mark, Step, ToolLog, agreement, chi2_tail};
use crate::repairs::{RepairFit, fit_repairs};
use crate::spread::{Apart, AtShape, FrequentFailer, ToolSpread, own_key, set_apart, spread};

/// Half the 95 % quantile of chi-square with one degree of freedom.
pub(crate) const CHI2_HALF: f64 = 1.920_729_410_347_062;
/// The shapes searched.
pub(crate) const SHAPE_RANGE: (f64, f64) = (0.05, 20.0);
/// Grid steps over restoration 0..=1 before the refinement.
const R_GRID: usize = 50;
/// Shuffles of the repair times in [`RepairAge`]'s test.
const SHUFFLES: u32 = 4_999;
/// Failures it takes to test whether the tools began as new, or fail alike.
const LEAST_FAILURES: usize = 8;
/// Repairs it takes at least.
const LEAST_REPAIRS: usize = 8;

/// What the failure clock does during a PM.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum PmClock {
    /// The clock stands still (a PM that restores, as the simulator's
    /// with `restoration` or `as_good_as_new`).
    #[default]
    Stops,
    /// The clock runs on: the PM's hours age the tool (the simulator's
    /// PMs without restoration; the fitted restoration then should be near 0).
    /// A failure due during a PM shows at its end; it counts as due
    /// somewhere in the PM.
    Runs,
}

/// How [`fit_failures_with`] reads the events.
#[derive(Debug, Clone, Default, PartialEq)]
#[non_exhaustive]
pub struct FitOptions {
    /// The failure clock during PMs.
    pub pm_clock: PmClock,
    /// The restoration of a PM, when known (clamped to 0..=1; NaN or
    /// `None`: fitted). Fixed, it is not a parameter: the shape interval is
    /// the likelihood's at that restoration and `restoration_ci95` stays
    /// empty. At shape 1 the restoration changes nothing, so a fitted one
    /// is not identified there and the profile interval of the shape is
    /// too narrow around 1; fix it to test for ageing.
    pub restoration: Option<f64>,
    /// Known restorations per key, over `restoration` (same rules; NaN:
    /// fitted). A key not in the events is an error
    /// ([`AnalyticsError::UnknownKey`]).
    pub restorations: BTreeMap<String, f64>,
    /// Known mean hours of a repair after a failure that damages the tool,
    /// per key (not above 0 or NaN: fitted; an unknown key is an error): a
    /// handful of such repairs does not fix their mean, the maintenance crew
    /// may know it. `FailureFit::repairs` then has `major` even when the log
    /// shows none (probability 0 with its upper bound), unless the hours are
    /// less than three times the usual repair.
    pub major_mttr_h: BTreeMap<String, f64>,
    /// Give each tool that fails more often than the others of its key a key of
    /// its own, `KEY/TOOL` (`KEY/TOOL#LOG` with several logs), and fit the others
    /// without it: the level of [`frequent_failers`](crate::frequent_failers)
    /// (`None`: all together). What is known of `KEY` holds for its tools, and
    /// what PMs restore is taken from the others.
    pub set_apart: Option<f64>,
}

impl FitOptions {
    /// Returns the value after `f` changed it (the type is `#[non_exhaustive]`).
    #[must_use]
    pub fn with(mut self, f: impl FnOnce(&mut Self)) -> Self {
        f(&mut self);
        self
    }
}

/// A failure model fitted to the tools of one key (tool group or type).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct FailureFit {
    /// The tools' key (tool group, or what `key_of` maps them to).
    pub key: String,
    /// Tools with events.
    pub tools: usize,
    /// Failures observed.
    pub failures: usize,
    /// Failures left out of the fit: the tool's age was not known (its first
    /// event, or a log of tools in use, [`FailureLog::in_use`]), or it had not
    /// run since a repair.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub failures_left_out: usize,
    /// Of them, failures shown at the end of a PM (due somewhere in it).
    #[serde(default)]
    pub failures_in_pm: usize,
    /// PMs ended (each restores `restoration` of the age).
    pub pms: usize,
    /// Maintenances after condition alarms (each renews the tool).
    pub maintenances: usize,
    /// Hours on the failure clock, summed over the tools.
    pub exposure_h: f64,
    /// Weibull shape (1: random failures, > 1: wear-out); with 2 or more failures.
    pub shape: Option<f64>,
    /// Weibull scale in hours.
    pub scale_h: Option<f64>,
    /// Share of the age a PM takes away; only when PMs were seen.
    pub restoration: Option<f64>,
    /// 95 % profile-likelihood interval of the shape.
    pub shape_ci95: Option<[f64; 2]>,
    /// 95 % profile-likelihood interval of the restoration.
    pub restoration_ci95: Option<[f64; 2]>,
    /// Log-likelihood at the fit (densities per hour).
    pub log_likelihood: Option<f64>,
    /// One-sided p-value of "the tools age" (shape > 1) against random
    /// failures (shape 1), from the signed root of the likelihood ratio:
    /// small when the data show wear-out, near 1 when the shape is below 1.
    /// With a fitted restoration it is too small at shape 1 (the
    /// restoration is not identified there); pass a known one to test.
    #[serde(default)]
    pub ageing_p: Option<f64>,
    /// p-value of "the tools were new where the log begins": the likelihood
    /// ratio of one age for all those taken as new for want of one against 0.
    /// Below, their first failures come too early (too late at shapes under 1)
    /// for new tools: give their ages, or leave out what they did before their
    /// first repair ([`FailureLog::in_use`]). With 8 failures or more.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_p: Option<f64>,
    /// Whether the repairs take longer the older the tool failed; with 8 or
    /// more repairs.
    #[serde(default)]
    pub repair_age: Option<RepairAge>,
    /// The repair times, and the failures that damage the tool among them;
    /// with 8 or more repairs.
    #[serde(default)]
    pub repairs: Option<RepairFit>,
    /// Whether the logs fitted together agree; with two logs or more that
    /// have tools of the key ([`fit_failures_in`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agreement: Option<LogAgreement>,
    /// Whether the key's tools fail alike, and the shape of a single tool if
    /// they do not; with 8 failures or more and two tools or more.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_spread: Option<ToolSpread>,
    /// The one tool of the key, set apart from those of the key named here
    /// ([`FitOptions::set_apart`]), and how it compared with them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub apart: Option<FrequentFailer>,
}

impl FailureFit {
    /// The key its tools came with: `key`, or for a tool set apart the one it
    /// was taken from.
    pub fn base_key(&self) -> &str {
        self.apart.as_ref().map_or(&self.key, |f| &f.key)
    }
}

/// The repairs of one key against the tool's age at the failure (its
/// virtual age: hours on the failure clock since it was as good as new, a
/// PM taking the fit's restoration off it). Long repairs that come with
/// age are damage by wear, which PMs prevent; a mean repair time, as
/// [`plan_pm`](crate::plan_pm) takes, then undervalues them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct RepairAge {
    /// Repairs seen to their end.
    pub repairs: usize,
    /// Mean repair hours of the younger half of the failures.
    pub younger_h: f64,
    /// Mean repair hours of the older half (with the middle one).
    pub older_h: f64,
    /// Age from which the older half starts, hours.
    pub split_h: f64,
    /// Highest age at a failure, hours: the data say nothing about older tools.
    pub oldest_h: f64,
    /// One-sided p-value of "older failures take longer to repair" against
    /// no relation: the share of random orders of the repair times with at
    /// least as large a sum of repair hours x rank of the age. Hours, not
    /// their ranks: a few long repairs carry the weight they have.
    pub p: f64,
}

/// What a stretch of a tool's failure clock starts after.
#[derive(Debug, Clone, Copy)]
enum Start {
    /// The tool's first event or what renewed it: age 0.
    New,
    /// PMs, back to back.
    Pms(u32),
    /// The end of a log that another carries on: the age it had there.
    Same,
    /// The log's first event, at a given age in hours (NaN: not known).
    At(f64),
    /// The tool's first event, taken as new for want of an age.
    First,
}

impl Start {
    /// The age left of `end`, a PM taking the share `r` off it.
    fn age(self, end: f64, r: f64) -> f64 {
        match self {
            Start::New | Start::First => 0.0,
            Start::Pms(1) => (1.0 - r) * end,
            Start::Pms(n) => pow(1.0 - r, f64::from(n)) * end,
            Start::Same => end,
            Start::At(age) => age,
        }
    }
}

/// A stretch of a tool's failure clock.
#[derive(Debug, Clone, Copy)]
struct Stretch {
    hours: f64,
    failed: bool,
    start: Start,
    /// A failure shown at a PM's end: its last hours, the PM's, in which it was due.
    pm_h: f64,
    /// Hours of the repair after a failure, once it ended.
    repair_h: Option<f64>,
    /// The log it ends in.
    log: usize,
}

enum Clock {
    Running {
        since: f64,
        start: Start,
    },
    /// In `pms` PMs back to back since `since`, the stretch before them
    /// `hours` long.
    Pm {
        since: f64,
        hours: f64,
        start: Start,
        pms: u32,
        renewing: bool,
    },
    /// `seen`: the last stretch ends with the failure.
    Down {
        since: f64,
        seen: bool,
    },
}

fn is_zero(n: &usize) -> bool {
    *n == 0
}

#[derive(Default)]
struct Key {
    /// Failures without an age.
    left_out: usize,
    pms: usize,
    maintenances: usize,
    /// Per tool.
    stretches: Vec<Vec<Stretch>>,
    /// The tool set apart, if it is that one's.
    apart: Option<FrequentFailer>,
    /// The tools, and the log each is in first.
    names: Vec<(String, usize)>,
    /// Tools in each log.
    logs: BTreeMap<usize, usize>,
}

impl Key {
    /// The key its tools came with, `key` being its own.
    fn base<'a>(&'a self, key: &'a str) -> &'a str {
        self.apart.as_ref().map_or(key, |f| &f.key)
    }
}

/// Fits a failure model per key: `key_of` maps tool id -> key (e.g. its
/// tool group or equipment type); when `None` or empty, a tool's key is its
/// id up to the last `-`. Keys in name order; tools without failures,
/// PMs or maintenances still count in `tools` and `exposure_h`. A failure as
/// a tool's first event is left out: how old the tool was is not known.
pub fn fit_failures(
    events: &[SimEvent],
    key_of: Option<&BTreeMap<String, String>>,
) -> Result<Vec<FailureFit>, AnalyticsError> {
    fit_failures_with(events, key_of, &FitOptions::default())
}

/// [`fit_failures`] with options: the failure clock during PMs and known
/// restorations.
pub fn fit_failures_with(
    events: &[SimEvent],
    key_of: Option<&BTreeMap<String, String>>,
    options: &FitOptions,
) -> Result<Vec<FailureFit>, AnalyticsError> {
    fit_failures_in(&[FailureLog::of(events)], key_of, options)
}

/// One model per key fitted to the tools of all `logs` (several years, or
/// several fabs with the same equipment types). A log without tools of a key
/// adds nothing to it. With two logs or more
/// [`FailureFit::agreement`] says whether they fit one model. A tool is taken
/// as new at its first event in each log; join a year that carries on where
/// another ended to that one by [`FailureLog::then`], and its tools keep
/// their age.
pub fn fit_failures_in(
    logs: &[FailureLog],
    key_of: Option<&BTreeMap<String, String>>,
    options: &FitOptions,
) -> Result<Vec<FailureFit>, AnalyticsError> {
    let fit = |apart: &Apart, only: Option<&BTreeSet<String>>| fit_keys(logs, key_of, options, apart, only);
    match options.set_apart {
        Some(alpha) => set_apart(logs.len(), alpha, fit, |f| f),
        None => fit(&Apart::new(), None),
    }
}

/// The fits of the keys `only` (`None`: all), the tools `apart` in keys of their own.
pub(crate) fn fit_keys(
    logs: &[FailureLog],
    key_of: Option<&BTreeMap<String, String>>,
    options: &FitOptions,
    apart: &Apart,
    only: Option<&BTreeSet<String>>,
) -> Result<Vec<FailureFit>, AnalyticsError> {
    let runs = options.pm_clock == PmClock::Runs;
    let mut keys: BTreeMap<String, Key> = BTreeMap::new();
    let mut from = 0;
    for log in logs {
        for tool in &log.tools {
            let steps = tool.steps(log);
            let parts = steps[0].0..=steps[steps.len() - 1].0;
            let own = apart.get(&(from + *parts.start(), tool.id.to_string()));
            let key = own.map_or_else(|| log.key(&tool.id, key_of), |f| Ok(own_key(f, logs.len())))?;
            let k = keys.entry(key).or_default();
            k.apart = own.cloned();
            let (stretches, pms, maintenances, left_out) = stretches(tool, &steps, from, log, runs);
            k.left_out += left_out;
            k.pms += pms;
            k.maintenances += maintenances;
            k.stretches.push(stretches);
            k.names.push((tool.id.to_string(), from + *parts.start()));
            for part in parts {
                *k.logs.entry(from + part).or_default() += 1;
            }
        }
        from += log.parts();
    }
    if let Some(key) = options.restorations.keys().chain(options.major_mttr_h.keys()).find(|k| !keys.contains_key(*k)) {
        return Err(AnalyticsError::UnknownKey(key.clone()));
    }
    let known = |r: f64| Some(r).filter(|r| !r.is_nan()).map(|r| r.clamp(0.0, 1.0));
    let fixed = options.restoration.and_then(known);
    let fixed_of = |key: &str| options.restorations.get(key).map_or(fixed, |&r| known(r));
    let wanted = |key: &str| only.is_none_or(|o| o.contains(key));
    let mut keys: Vec<(String, Key)> = keys.into_iter().filter(|(key, _)| wanted(key)).collect();
    for (key, k) in &mut keys {
        let renews = fixed_of(k.base(key)) == Some(1.0);
        for tool in &mut k.stretches {
            // from the first stretch on whose age is known
            if tool.first().is_some_and(|s| matches!(s.start, Start::At(a) if a.is_nan())) {
                let at = tool.iter().position(|s| match s.start {
                    Start::New => true,
                    Start::Pms(_) => renews,
                    Start::Same | Start::At(_) | Start::First => false,
                });
                let unknown = tool.drain(..at.unwrap_or(tool.len()));
                k.left_out += unknown.filter(|s| s.failed).count();
            }
        }
    }
    let fit_all = |keys: &[(String, Key)], others: &BTreeMap<String, f64>| {
        crate::par_map(keys, |(key, k)| {
            let base = k.base(key);
            let fixed = fixed_of(base).or_else(|| others.get(base).copied());
            let major = options.major_mttr_h.get(base).copied().filter(|&h| h > 0.0 && h.is_finite());
            let mut out = fit(key.clone(), k, fixed, major);
            out.apart.clone_from(&k.apart);
            out
        })
    };
    let (own, keys): (Vec<_>, Vec<_>) = keys.into_iter().partition(|(_, k)| k.apart.is_some());
    let mut fits = fit_all(&keys, &BTreeMap::new());
    if !own.is_empty() {
        // one tool says little about what a PM restores; it is the PM of the others
        let others = fits.iter().filter_map(|f| Some((f.key.clone(), f.restoration?))).collect();
        fits.extend(fit_all(&own, &others));
        fits.sort_by(|a, b| a.key.cmp(&b.key));
    }
    Ok(fits)
}

/// A tool's stretches from its `steps` in `log`, its PMs and its maintenances after condition alarms; `from`: the number
/// of the log's first part; `runs`: the clock runs through PMs.
///
/// Also counts the failures without an age, which end no stretch.
fn stretches(
    tool: &ToolLog,
    steps: &[(usize, f64, Step)],
    from: usize,
    log: &FailureLog,
    runs: bool,
) -> (Vec<Stretch>, usize, usize, usize) {
    // hours of a PM (back to back) since `since` up to `t` that age the tool
    let during = |since: f64, t: f64| if runs { (t - since) / 60.0 } else { 0.0 };
    let first = &tool.spells[0];
    let (since, start) = match (log.installed(&tool.id), log.age(&tool.id)) {
        (Some(t), age) => (t, age.filter(|a| !a.is_nan()).map_or(Start::New, Start::At)),
        (None, Some(age)) => (log.start(first.part), Start::At(age)),
        (None, None) => (first.since, Start::First),
    };
    let mut clock = Clock::Running { since, start };
    let mut left_out = 0;
    let mut stretches: Vec<Stretch> = Vec::new();
    let (mut renewing_next, mut pms, mut maintenances) = (false, 0, 0);
    for &(part, t, step) in steps {
        let log = from + part;
        let mark = match step {
            Step::Seen(mark) => mark,
            Step::Repaired => {
                clock = Clock::Running { since: t, start: Start::New };
                renewing_next = false;
                continue;
            }
            Step::End => {
                let (hours, start) = match clock {
                    // taken out before its first event: no hour
                    Clock::Running { since, start } => ((t - since).max(0.0) / 60.0, start),
                    Clock::Pm { since, hours, start, .. } => (hours + during(since, t), start),
                    Clock::Down { .. } => break,
                };
                stretches.push(Stretch { repair_h: None, hours, failed: false, start, pm_h: 0.0, log });
                break;
            }
            Step::Cut => {
                let (hours, start) = match &mut clock {
                    Clock::Running { since, start } => {
                        let hours = (t - std::mem::replace(since, t)) / 60.0;
                        (hours, std::mem::replace(start, Start::Same))
                    }
                    // up to the PM; a failure due in it shows at its end only
                    Clock::Pm { hours, start, .. } => (std::mem::take(hours), std::mem::replace(start, Start::Same)),
                    Clock::Down { .. } => continue,
                };
                stretches.push(Stretch { repair_h: None, hours, failed: false, start, pm_h: 0.0, log });
                continue;
            }
        };
        match (mark, &mut clock) {
            // no hour run since a repair or the tool's first event: its age is
            // not known, or it did not run again
            (Mark::Failure, &mut Clock::Running { since, start })
                if t <= since && matches!(start, Start::New | Start::First | Start::At(0.0)) =>
            {
                clock = Clock::Down { since: t, seen: false };
                left_out += 1;
            }
            (Mark::Failure, &mut Clock::Running { since, start }) => {
                let hours = (t - since) / 60.0;
                stretches.push(Stretch { repair_h: None, hours, failed: true, start, pm_h: 0.0, log });
                clock = Clock::Down { since: t, seen: true };
            }
            // a failure due during a PM that does not restore shows at
            // its end; its clock ran through the PM, it was due in it
            (Mark::Failure, &mut Clock::Pm { since, hours, start, .. }) => {
                let pm_h = (t - since) / 60.0;
                let hours = hours + pm_h;
                stretches.push(Stretch { repair_h: None, hours, failed: true, start, pm_h, log });
                clock = Clock::Down { since: t, seen: true };
            }
            (Mark::Repair, &mut Clock::Down { since, seen }) => {
                if seen {
                    stretches.last_mut().expect("it failed").repair_h = Some((t - since) / 60.0);
                }
                clock = Clock::Running { since: t, start: Start::New };
            }
            // broken down since before the log
            (Mark::Repair, &mut Clock::Running { start: Start::First | Start::At(_), .. }) => {
                clock = Clock::Running { since: t, start: Start::New };
            }
            (Mark::Predictive, _) => renewing_next = true,
            (Mark::Pm, &mut Clock::Running { since, start }) => {
                let renewing = std::mem::take(&mut renewing_next);
                clock = Clock::Pm { since: t, hours: (t - since) / 60.0, start, pms: 1, renewing };
            }
            // the next PM due starts as one ends
            (Mark::Pm, Clock::Pm { pms, renewing, .. }) => {
                *pms += 1;
                *renewing |= std::mem::take(&mut renewing_next);
            }
            (Mark::Other, &mut Clock::Pm { since, hours, start, pms: n, renewing }) => {
                let hours = hours + during(since, t);
                stretches.push(Stretch { repair_h: None, hours, failed: false, start, pm_h: 0.0, log });
                if renewing {
                    maintenances += 1;
                    pms += n as usize - 1;
                } else {
                    pms += n as usize;
                }
                clock = Clock::Running { since: t, start: if renewing { Start::New } else { Start::Pms(n) } };
            }
            _ => {}
        }
    }
    (stretches, pms, maintenances, left_out)
}

/// The data of one key, for the likelihood.
#[derive(Clone, Copy)]
struct Data<'a> {
    tools: &'a [Vec<Stretch>],
    /// Failures at a known age.
    failures: f64,
    /// Failures due in a PM (interval-censored).
    in_pm: usize,
    /// Age where they start of the tools taken as new for want of one.
    first: f64,
}

/// The sums of the likelihood at a shape and restoration.
struct Sums {
    /// Cumulative hazards x^k - v^k, to the PM's start for a failure in a PM.
    a: f64,
    /// ln ages at the failures of known age.
    l: f64,
    /// x^k - x0^k of each failure in a PM (its age x0 at the PM's start, x at its end).
    d: Vec<f64>,
}

impl Data<'_> {
    /// Log-likelihood at shape `k` and restoration `r`, the scale profiled
    /// out. With theta = scale^-k it is F ln k + F ln theta + (k - 1) L -
    /// theta A + sum ln(1 - e^(-theta d)), F the failures of known age; without
    /// failures in PMs theta = F / A: F ln k - F ln(A / F) + (k - 1) L - F.
    fn ll(&self, k: f64, r: f64) -> f64 {
        let s = self.sums(k, r);
        let f = self.failures;
        if s.d.is_empty() {
            return f * ln(k) - f * ln(s.a / f) + (k - 1.0) * s.l - f;
        }
        let theta = self.theta(&s);
        f * ln(k) + f * ln(theta) + (k - 1.0) * s.l - theta * s.a
            + s.d.iter().map(|&d| ln(-expm1(-theta * d))).sum::<f64>()
    }

    /// The theta of the most likely scale: the root of F / theta - A +
    /// sum d / (e^(theta d) - 1), which falls in theta.
    fn theta(&self, s: &Sums) -> f64 {
        let f = self.failures;
        if s.d.is_empty() {
            return f / s.a;
        }
        let slope = |t: f64| f / t - s.a + s.d.iter().map(|&d| d / expm1(t * d)).sum::<f64>();
        let n = f + s.d.len() as f64;
        let start = n / (s.a + s.d.iter().sum::<f64>());
        let (mut lo, mut hi) = (start, start);
        while slope(lo) < 0.0 && lo > 1e-300 {
            lo /= 2.0;
        }
        while slope(hi) > 0.0 && hi < 1e300 {
            hi *= 2.0;
        }
        for _ in 0..100 {
            let m = (lo * hi).sqrt();
            if slope(m) > 0.0 {
                lo = m;
            } else {
                hi = m;
            }
            if hi / lo < 1.0 + 1e-13 {
                break;
            }
        }
        (lo * hi).sqrt()
    }

    fn sums(&self, k: f64, r: f64) -> Sums {
        self.sums_in(None, k, r)
    }

    /// The sums over the stretches of one log (`None`: all).
    fn sums_in(&self, log: Option<usize>, k: f64, r: f64) -> Sums {
        let (mut a, mut l) = (0.0, 0.0);
        let mut d = Vec::with_capacity(self.in_pm);
        for tool in self.tools {
            let mut end = 0.0;
            for s in tool {
                let v = if matches!(s.start, Start::First) { self.first } else { s.start.age(end, r) };
                let x = v + s.hours;
                if log.is_some_and(|l| l != s.log) {
                    end = x;
                    continue;
                }
                if s.failed && s.pm_h > 0.0 {
                    let x0 = x - s.pm_h;
                    let at = pow(x0, k);
                    a += at - pow(v, k);
                    d.push(pow(x, k) - at);
                } else {
                    a += pow(x, k) - pow(v, k);
                    if s.failed {
                        l += ln(x);
                    }
                }
                end = x;
            }
        }
        Sums { a, l, d }
    }

    /// The tools apart. A failure in a PM counts as due in the middle of its
    /// hazard there: 1 - e^-h is h e^(-h / 2) but for h^3 / 24.
    fn by_tool(&self, k: f64, r: f64) -> AtShape {
        let mut rest = 0.0;
        let one = |tool: &Vec<Stretch>| {
            let s = Data { tools: std::slice::from_ref(tool), ..*self }.sums(k, r);
            let n = tool.iter().filter(|s| s.failed).count();
            rest += (n - s.d.len()) as f64 * ln(k) + (k - 1.0) * s.l + s.d.iter().map(|&d| ln(d)).sum::<f64>();
            (n as f64, s.a + s.d.iter().sum::<f64>() / 2.0)
        };
        let tools = self.tools.iter().map(one).collect();
        (tools, rest)
    }

    /// The best shape at restoration `r` and its log-likelihood.
    fn best_k(&self, r: f64) -> (f64, f64) {
        let (lo, hi) = (ln(SHAPE_RANGE.0), ln(SHAPE_RANGE.1));
        let x = golden(lo, hi, 60, |x| self.ll(exp(x), r));
        let k = exp(x);
        (k, self.ll(k, r))
    }

    /// The best restoration at shape `k` (grid, then golden section).
    fn best_r(&self, k: f64) -> f64 {
        let i = argmax((0..=R_GRID).map(|i| self.ll(k, i as f64 / R_GRID as f64)));
        let step = 1.0 / R_GRID as f64;
        let (lo, hi) = ((i as f64 * step - step).max(0.0), (i as f64 * step + step).min(1.0));
        golden(lo, hi, 40, |r| self.ll(k, r))
    }
}

fn fit(key: String, k: &Key, fixed: Option<f64>, major_mttr_h: Option<f64>) -> FailureFit {
    let failures = k.stretches.iter().flatten().filter(|s| s.failed).count();
    let exposure_h = k.stretches.iter().flatten().map(|s| s.hours).sum::<f64>();
    let mut out = FailureFit {
        key,
        tools: k.stretches.len(),
        failures,
        failures_left_out: k.left_out,
        failures_in_pm: k.stretches.iter().flatten().filter(|s| s.failed && s.pm_h > 0.0).count(),
        pms: k.pms,
        maintenances: k.maintenances,
        exposure_h: py_round(exposure_h, 1),
        shape: None,
        scale_h: None,
        restoration: None,
        shape_ci95: None,
        restoration_ci95: None,
        log_likelihood: None,
        ageing_p: None,
        start_p: None,
        repair_age: None,
        repairs: None,
        agreement: None,
        tool_spread: None,
        apart: None,
    };
    if failures < 2 {
        return out;
    }
    let in_pm = k.stretches.iter().flatten().filter(|s| s.failed && s.pm_h > 0.0).count();
    let d = Data { tools: &k.stretches, failures: (failures - in_pm) as f64, in_pm, first: 0.0 };
    let pm_r = k.stretches.iter().flatten().any(|s| matches!(s.start, Start::Pms(_)));
    let with_r = pm_r && fixed.is_none();
    // profile over r: grid, then golden section around the best grid point
    let (shape, r, best) = if let (true, Some(r)) = (pm_r, fixed) {
        let (k, ll) = d.best_k(r);
        (k, r, ll)
    } else if with_r {
        let grid: Vec<(f64, f64)> = (0..=R_GRID).map(|i| d.best_k(i as f64 / R_GRID as f64)).collect();
        let i = argmax(grid.iter().map(|g| g.1));
        let step = 1.0 / R_GRID as f64;
        let (lo, hi) = ((i as f64 * step - step).max(0.0), (i as f64 * step + step).min(1.0));
        let r = golden(lo, hi, 40, |r| d.best_k(r).1);
        let (k, ll) = d.best_k(r);
        if ll >= grid[i].1 { (k, r, ll) } else { (grid[i].0, i as f64 * step, grid[i].1) }
    } else {
        let (k, ll) = d.best_k(0.0);
        (k, 0.0, ll)
    };
    let sums = d.sums(shape, r);
    let scale =
        if sums.d.is_empty() { pow(sums.a / d.failures, 1.0 / shape) } else { pow(d.theta(&sums), -1.0 / shape) };
    let cut = best - CHI2_HALF;
    // shape interval: the profile over r at each shape (r fixed without PMs)
    let prof_k = |k: f64| if with_r { d.ll(k, d.best_r(k)) } else { d.ll(k, r) };
    let lk = ln(shape);
    let k_lo = exp(bound(lk, ln(SHAPE_RANGE.0), |x| prof_k(exp(x)) >= cut));
    let k_hi = exp(bound(lk, ln(SHAPE_RANGE.1), |x| prof_k(exp(x)) >= cut));
    out.shape = Some(py_round(shape, 3));
    out.scale_h = Some(py_round(scale, 2));
    out.shape_ci95 = Some([py_round(k_lo, 3), py_round(k_hi, 3)]);
    out.log_likelihood = Some(py_round(best, 3));
    // at shape 1 the restoration drops out: d.ll(1, r) is the same for any r
    let lr = (2.0 * (best - d.ll(1.0, r))).max(0.0);
    let z = if shape >= 1.0 { lr.sqrt() } else { -lr.sqrt() };
    out.ageing_p = Some(py_round(0.5 * erfc(z / std::f64::consts::SQRT_2), 6));
    out.start_p = start_p(&d, r, scale, best);
    if pm_r && fixed.is_some() {
        out.restoration = Some(py_round(r, 3));
    }
    if with_r {
        let inside = |r: f64| d.best_k(r).1 >= cut;
        out.restoration = Some(py_round(r, 3));
        out.restoration_ci95 = Some([py_round(bound(r, 0.0, inside), 3), py_round(bound(r, 1.0, inside), 3)]);
    }
    let mut seen: Vec<(f64, f64)> =
        k.stretches.iter().flat_map(|t| ages(t, r)).filter_map(|(age, s)| Some((age, s.repair_h?))).collect();
    seen.sort_by(|a, b| a.0.total_cmp(&b.0));
    out.repair_age = repair_age(&seen);
    out.repairs = fit_repairs(&seen, major_mttr_h);
    out.agreement = agree(k, shape, r, d.theta(&sums), out.repairs.as_ref());
    if failures >= LEAST_FAILURES {
        out.tool_spread = spread(&k.names, (!with_r).then_some(r), |shape, r| d.by_tool(shape, r));
    }
    out
}

/// [`FailureFit::start_p`] at the restoration `r`, `best` the log-likelihood with
/// tools new at the start. The shape is fitted again at each age.
fn start_p(d: &Data, r: f64, scale: f64, best: f64) -> Option<f64> {
    let first = d.tools.iter().flatten().any(|s| matches!(s.start, Start::First));
    if !first || d.failures as usize + d.in_pm < LEAST_FAILURES {
        return None;
    }
    let ll = |x: f64| {
        let d = Data { first: scale * exp(x), ..*d };
        let k = golden(ln(SHAPE_RANGE.0), ln(SHAPE_RANGE.1), 25, |k| d.ll(exp(k), r));
        d.ll(exp(k), r)
    };
    // ages from a 20th to 4 times the scale, on a grid, then refined
    let step = ln(80.0) / 9.0;
    let grid: Vec<f64> = (0..10).map(|i| ln(0.05) + step * f64::from(i)).collect();
    let i = argmax(grid.iter().map(|&x| ll(x)));
    let x = golden(grid[i] - step, grid[i] + step, 10, ll);
    let lr = (2.0 * (ll(x).max(ll(grid[i])) - best)).max(0.0);
    // an age is not below 0: half the time the ratio is 1 when they were new
    Some(if lr > 0.0 { py_round(0.5 * erfc((lr / 2.0).sqrt()), 6) } else { 1.0 })
}

/// p-value of "the tools were new where the logs begin" over all keys: the
/// [`FailureFit::start_p`] of `fits` combined by Fisher's method; `None`
/// without any. Whether a log begins with tools in use is a matter of the
/// log, and among many keys some look so by chance.
pub fn combined_start_p<'a>(fits: impl IntoIterator<Item = &'a FailureFit>) -> Option<f64> {
    let p: Vec<f64> = fits.into_iter().filter_map(|f| f.start_p).collect();
    // rounded to 6 digits: 0 is less than half of the last
    let x = -2.0 * p.iter().map(|p| ln(p.max(5e-7))).sum::<f64>();
    (!p.is_empty()).then(|| py_round(chi2_tail(x, 2 * p.len()), 6))
}

/// The logs of a key against its fit (`theta` = scale^-shape); `None` with
/// fewer than two.
fn agree(k: &Key, shape: f64, r: f64, theta: f64, fit: Option<&RepairFit>) -> Option<LogAgreement> {
    let (mut shares, mut repairs) = (Vec::new(), Vec::new());
    for (&log, &tools) in &k.logs {
        let failures = k.stretches.iter().flatten().filter(|s| s.failed && s.log == log).count();
        let sums = Data { tools: &k.stretches, failures: 0.0, in_pm: 0, first: 0.0 }.sums_in(Some(log), shape, r);
        // the hazard run through; for a failure in a PM its mean up to it. Over
        // all logs this sums to the failures seen, as the fitted scale makes it
        let within = |d: &f64| 1.0 - theta * d / expm1(theta * d);
        let expected = theta * sums.a + sums.d.iter().map(within).sum::<f64>();
        let seen: Vec<(f64, f64)> = k
            .stretches
            .iter()
            .flat_map(|t| ages(t, r))
            .filter_map(|(age, s)| Some((age, s.repair_h.filter(|_| s.log == log)?)))
            .collect();
        shares.push(LogShare {
            log,
            tools,
            failures,
            expected_failures: py_round(expected, 2),
            repairs: seen.len(),
            mttr_h: (!seen.is_empty()).then(|| py_round(seen.iter().map(|s| s.1).sum::<f64>() / seen.len() as f64, 3)),
            majors: None,
            youngest_major_h: None,
        });
        repairs.push(seen);
    }
    (shares.len() >= 2).then(|| agreement(shares, &repairs, fit))
}

/// The age at the end of each stretch, a PM taking the share `r` off it.
fn ages(tool: &[Stretch], r: f64) -> impl Iterator<Item = (f64, &Stretch)> {
    let mut end = 0.0;
    tool.iter().map(move |s| {
        end = s.hours + s.start.age(end, r);
        (end, s)
    })
}

/// [`RepairAge`] of the repairs `(age, hours)`, in order of age; `None` with
/// fewer than [`LEAST_REPAIRS`].
fn repair_age(seen: &[(f64, f64)]) -> Option<RepairAge> {
    let n = seen.len();
    if n < LEAST_REPAIRS {
        return None;
    }
    // ranks about their mean, equal ages sharing theirs
    let mut rank = vec![0.0; n];
    let mut i = 0;
    while i < n {
        let j = i + seen[i..].iter().take_while(|s| s.0 == seen[i].0).count();
        rank[i..j].fill((i as f64 + j as f64 - n as f64) / 2.0);
        i = j;
    }
    let mut hours: Vec<f64> = seen.iter().map(|s| s.1).collect();
    let total = hours.iter().sum::<f64>();
    let sum = |h: &[f64]| h.iter().zip(&rank).map(|(h, r)| h * r).sum::<f64>();
    let least = sum(&hours) - 1e-9 * total * n as f64;
    let half = n / 2;
    let mean = |h: &[f64]| h.iter().sum::<f64>() / h.len() as f64;
    let (younger, older) = (mean(&hours[..half]), mean(&hours[half..]));
    let mut rng = PyRandom::new(0);
    let mut reached = 1;
    for _ in 0..SHUFFLES {
        for i in (1..n).rev() {
            hours.swap(i, (rng.random() * (i + 1) as f64) as usize);
        }
        reached += u32::from(sum(&hours) >= least);
    }
    Some(RepairAge {
        repairs: n,
        younger_h: py_round(younger, 3),
        older_h: py_round(older, 3),
        split_h: py_round(seen[half].0, 1),
        oldest_h: py_round(seen[n - 1].0, 1),
        p: f64::from(reached) / f64::from(SHUFFLES + 1),
    })
}

/// Index of the largest value (the first of equals; NaN never wins).
pub(crate) fn argmax(values: impl Iterator<Item = f64>) -> usize {
    let mut best = (0, f64::NEG_INFINITY);
    for (i, v) in values.enumerate() {
        if v > best.1 {
            best = (i, v);
        }
    }
    best.0
}

/// Golden-section search for the maximum of a unimodal `f` on `[lo, hi]`.
pub(crate) fn golden(mut lo: f64, mut hi: f64, iterations: usize, f: impl Fn(f64) -> f64) -> f64 {
    const G: f64 = 0.618_033_988_749_894_8;
    let (mut a, mut b) = (hi - G * (hi - lo), lo + G * (hi - lo));
    let (mut fa, mut fb) = (f(a), f(b));
    for _ in 0..iterations {
        if fa < fb {
            lo = a;
            (a, fa) = (b, fb);
            b = lo + G * (hi - lo);
            fb = f(b);
        } else {
            hi = b;
            (b, fb) = (a, fa);
            a = hi - G * (hi - lo);
            fa = f(a);
        }
    }
    if fa >= fb { a } else { b }
}

/// The interval's end between `from` (inside) and `limit`: `limit` when it
/// is inside, else where `inside` turns false, by bisection.
pub(crate) fn bound(from: f64, limit: f64, inside: impl Fn(f64) -> bool) -> f64 {
    bound_in(50, from, limit, inside)
}

/// [`bound`] by `halvings` of the interval.
pub(crate) fn bound_in(halvings: usize, from: f64, limit: f64, inside: impl Fn(f64) -> bool) -> f64 {
    if inside(limit) {
        return limit;
    }
    let (mut a, mut b) = (from, limit);
    for _ in 0..halvings {
        let m = 0.5 * (a + b);
        if inside(m) {
            a = m;
        } else {
            b = m;
        }
    }
    0.5 * (a + b)
}
