//! A failure model per key chosen by AIC or BIC ([`select_failure_models`],
//! [`select_failure_models_with`]): how
//! the PMs of that key act on the failure clock is not known from the
//! events alone, so each key gets the reading that explains its failures
//! best.
//!
//! Candidates, in this order (the first of equal AIC wins):
//! 1. the clock stops in PMs, restoration fitted (PMs that restore);
//! 2. the clock stops, restoration 0;
//! 3. the clock runs through PMs, restoration fitted;
//! 4. the clock runs through PMs, restoration 0 (PMs that restore nothing).
//!
//! They are likelihoods of the same observations under different age
//! processes: a tool surviving a PM has probability 1 with the clock
//! stopped and less with it running, and a failure due during a PM (shown
//! at its end) cannot happen with it stopped, so a key with such failures
//! gets no stopped candidate. AIC = 2 parameters - 2 log-likelihood (shape
//! and scale, plus the restoration when fitted and PMs were seen). With a
//! fixed restoration the ageing test holds its level at shape 1, where a
//! fitted one is not identified. BIC = parameters x ln(failures) - 2
//! log-likelihood: the number of failures as the sample size, as for
//! censored data (Volinsky and Raftery 2000); it charges the fitted
//! restoration more than AIC once a key has 8 failures or more.
//!
//! A key whose restoration is known ([`SelectOptions::restorations`]) gets
//! only the two clocks at that restoration (2 parameters each).

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use wafertwin_core::SimEvent;
use wafertwin_numeric::math::ln;
use wafertwin_numeric::py_round;

use crate::reliability::fit_keys;
use crate::spread::{Apart, set_apart};
use crate::{AnalyticsError, FailureFit, FailureLog, FitOptions, PmClock};

/// One candidate reading of a key's PMs and how well it fits.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct ModelChoice {
    /// The failure clock during PMs.
    pub pm_clock: PmClock,
    /// The restoration it was fixed at (`None`: fitted).
    pub fixed_restoration: Option<f64>,
    /// Log-likelihood at its fit (with 2 or more failures).
    pub log_likelihood: Option<f64>,
    /// Akaike's information criterion (lower is better); none without a
    /// fit or for a stopped clock when failures were due during PMs.
    pub aic: Option<f64>,
    /// Schwarz's Bayesian criterion, on the same terms (lower is better).
    #[serde(default)]
    pub bic: Option<f64>,
}

/// The criterion [`select_failure_models_with`] chooses by.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum Criterion {
    /// Akaike's: 2 parameters - 2 log-likelihood.
    #[default]
    Aic,
    /// Schwarz's: parameters x ln(failures) - 2 log-likelihood.
    Bic,
}

impl ModelChoice {
    /// Its value of `criterion`.
    #[must_use]
    pub fn score(&self, criterion: Criterion) -> Option<f64> {
        match criterion {
            Criterion::Aic => self.aic,
            Criterion::Bic => self.bic,
        }
    }
}

/// How [`select_failure_models_with`] chooses.
#[derive(Debug, Clone, Default, PartialEq)]
#[non_exhaustive]
pub struct SelectOptions {
    /// The criterion (default AIC).
    pub criterion: Criterion,
    /// Known restorations per key (clamped to 0..=1): such a key compares
    /// the clock stopping and running at it. A key not in the events is
    /// an error.
    pub restorations: BTreeMap<String, f64>,
    /// Known mean hours of a major repair per key, as
    /// [`FitOptions::major_mttr_h`].
    pub major_mttr_h: BTreeMap<String, f64>,
    /// Keys of their own for the tools that fail often, as
    /// [`FitOptions::set_apart`]; each gets its own choice.
    pub set_apart: Option<f64>,
}

impl SelectOptions {
    /// Returns the value after `f` changed it (the type is `#[non_exhaustive]`).
    #[must_use]
    pub fn with(mut self, f: impl FnOnce(&mut Self)) -> Self {
        f(&mut self);
        self
    }
}

/// The fit of the candidate chosen for one key.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct SelectedFit {
    /// The chosen candidate's fit.
    pub fit: FailureFit,
    /// The chosen candidate.
    pub chosen: ModelChoice,
    /// All candidates, in the order of the module docs.
    pub candidates: Vec<ModelChoice>,
    /// The criterion it was chosen by.
    #[serde(default)]
    pub criterion: Criterion,
}

/// The candidates: (clock, fixed restoration).
const CANDIDATES: [(PmClock, Option<f64>); 4] =
    [(PmClock::Stops, None), (PmClock::Stops, Some(0.0)), (PmClock::Runs, None), (PmClock::Runs, Some(0.0))];

/// Fits every candidate per key (`key_of` as in
/// [`fit_failures`](crate::fit_failures)) and keeps the one of least AIC;
/// keys without a fit (fewer than 2 failures) keep the first. Keys in name
/// order.
pub fn select_failure_models(
    events: &[SimEvent],
    key_of: Option<&BTreeMap<String, String>>,
) -> Result<Vec<SelectedFit>, AnalyticsError> {
    select_failure_models_with(events, key_of, &SelectOptions::default())
}

/// [`select_failure_models`] by a criterion and with known restorations.
pub fn select_failure_models_with(
    events: &[SimEvent],
    key_of: Option<&BTreeMap<String, String>>,
    options: &SelectOptions,
) -> Result<Vec<SelectedFit>, AnalyticsError> {
    select_failure_models_in(&[FailureLog::of(events)], key_of, options)
}

/// [`select_failure_models_with`] on the tools of several logs, as
/// [`fit_failures_in`](crate::fit_failures_in).
pub fn select_failure_models_in(
    logs: &[FailureLog],
    key_of: Option<&BTreeMap<String, String>>,
    options: &SelectOptions,
) -> Result<Vec<SelectedFit>, AnalyticsError> {
    let select = |apart: &Apart, only: Option<&BTreeSet<String>>| select_keys(logs, key_of, options, apart, only);
    match options.set_apart {
        Some(alpha) => set_apart(logs.len(), alpha, select, |s| &s.fit),
        None => select(&Apart::new(), None),
    }
}

/// The choices of the keys `only` (`None`: all), the tools `apart` in keys of their own.
fn select_keys(
    logs: &[FailureLog],
    key_of: Option<&BTreeMap<String, String>>,
    options: &SelectOptions,
    apart: &Apart,
    only: Option<&BTreeSet<String>>,
) -> Result<Vec<SelectedFit>, AnalyticsError> {
    let criterion = options.criterion;
    let known: BTreeMap<String, f64> =
        options.restorations.iter().map(|(k, &r)| (k.clone(), r.clamp(0.0, 1.0))).collect();
    // with a known restoration the candidates of restoration 0 fit at it
    let fits: Vec<Vec<FailureFit>> = CANDIDATES
        .iter()
        .map(|&(clock, r)| {
            let o = FitOptions::default().with(|o| {
                o.pm_clock = clock;
                o.restoration = r;
                o.major_mttr_h.clone_from(&options.major_mttr_h);
                o.restorations = if r.is_some() { known.clone() } else { BTreeMap::new() };
            });
            fit_keys(logs, key_of, &o, apart, only)
        })
        .collect::<Result<_, _>>()?;
    let keys = fits[0].len();
    let mut out = Vec::with_capacity(keys);
    for i in 0..keys {
        let r_known = known.get(fits[0][i].base_key()).copied();
        let (choices, fitted): (Vec<_>, Vec<_>) = CANDIDATES
            .iter()
            .zip(&fits)
            .filter(|((_, r), _)| r_known.is_none() || r.is_some())
            .map(|(&(clock, r), f)| ((clock, r_known.or(r)), f))
            .unzip();
        let candidates: Vec<ModelChoice> = choices
            .iter()
            .zip(&fitted)
            .map(|(&(pm_clock, fixed_restoration), f)| {
                let f = &f[i];
                let params = 2.0 + if fixed_restoration.is_none() && f.restoration.is_some() { 1.0 } else { 0.0 };
                let ll = f.log_likelihood.filter(|_| pm_clock == PmClock::Runs || f.failures_in_pm == 0);
                ModelChoice {
                    pm_clock,
                    fixed_restoration,
                    log_likelihood: f.log_likelihood,
                    aic: ll.map(|ll| py_round(2.0 * params - 2.0 * ll, 3)),
                    bic: ll.map(|ll| py_round(params * ln(f.failures as f64) - 2.0 * ll, 3)),
                }
            })
            .collect();
        let best = (0..candidates.len()).fold(0, |b, j| {
            match (candidates[j].score(criterion), candidates[b].score(criterion)) {
                (Some(x), Some(y)) if x < y => j,
                (Some(_), None) => j,
                _ => b,
            }
        });
        out.push(SelectedFit { fit: fitted[best][i].clone(), chosen: candidates[best].clone(), candidates, criterion });
    }
    Ok(out)
}
