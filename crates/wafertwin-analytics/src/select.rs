//! A failure model per key chosen by AIC ([`select_failure_models`]): how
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
//! fitted one is not identified.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use wafertwin_core::SimEvent;
use wafertwin_numeric::py_round;

use crate::{AnalyticsError, FailureFit, FitOptions, PmClock, fit_failures_with};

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
    let fits: Vec<Vec<FailureFit>> = CANDIDATES
        .iter()
        .map(|&(clock, r)| {
            let o = FitOptions::default().with(|o| {
                o.pm_clock = clock;
                o.restoration = r;
            });
            fit_failures_with(events, key_of, &o)
        })
        .collect::<Result<_, _>>()?;
    let keys = fits[0].len();
    let mut out = Vec::with_capacity(keys);
    for i in 0..keys {
        let candidates: Vec<ModelChoice> = CANDIDATES
            .iter()
            .zip(&fits)
            .map(|(&(pm_clock, fixed_restoration), f)| {
                let f = &f[i];
                let params = 2.0 + if fixed_restoration.is_none() && f.restoration.is_some() { 1.0 } else { 0.0 };
                ModelChoice {
                    pm_clock,
                    fixed_restoration,
                    log_likelihood: f.log_likelihood,
                    aic: f
                        .log_likelihood
                        .filter(|_| pm_clock == PmClock::Runs || f.failures_in_pm == 0)
                        .map(|ll| py_round(2.0 * params - 2.0 * ll, 3)),
                }
            })
            .collect();
        let best = (0..candidates.len()).fold(0, |b, j| match (candidates[j].aic, candidates[b].aic) {
            (Some(x), Some(y)) if x < y => j,
            (Some(_), None) => j,
            _ => b,
        });
        out.push(SelectedFit { fit: fits[best][i].clone(), chosen: candidates[best].clone(), candidates });
    }
    Ok(out)
}
