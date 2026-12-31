//! Whether the tools of a key fail alike, and which of them fail often.
//!
//! One model for tools of which some fail more often than others comes out with
//! too low a shape: the short lives are those of the bad tools, the long ones
//! those of the good ones, which looks like failures at random. Here each tool's
//! hazard is the common Weibull one times a factor of its own, gamma distributed
//! with mean 1 (a frailty): its variance is what the tools differ by, and the
//! shape is that of a single tool.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use wafertwin_numeric::math::{erfc, exp, ln};
use wafertwin_numeric::py_round;

use crate::AnalyticsError;
use crate::reliability::{CHI2_HALF, FailureFit, SHAPE_RANGE, argmax, bound_in, golden};

/// Variances of the tools' factors looked at.
const SPREAD_RANGE: (f64, f64) = (1e-3, 100.0);

/// Whether the tools of a key fail alike.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct ToolSpread {
    /// p-value of "all tools fail alike": the likelihood ratio of failure rates
    /// that vary from tool to tool against one for all.
    pub p: f64,
    /// Standard deviation of the tools' failure rates at the same age, as a share
    /// of their mean (0: alike).
    pub spread: f64,
    /// Weibull shape of a single tool, the tools' rates allowed to differ; the
    /// fit's own `shape` is lower when they do.
    pub shape: f64,
    /// Its 95 % profile-likelihood interval.
    pub shape_ci95: [f64; 2],
    /// Share of the age a PM takes away, fitted along unless it is known; 0
    /// without PMs.
    pub restoration: f64,
    /// The tools, in the logs' order.
    pub tools: Vec<ToolShare>,
}

/// One tool's part in a key's fit.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct ToolShare {
    /// The tool.
    pub tool: String,
    /// Which log it is in (its first part), from 0 in the order given.
    pub log: usize,
    /// Failures observed.
    pub failures: usize,
    /// Failures expected at its ages if it failed like the key's tools together.
    pub expected_failures: f64,
    /// Its failure rate over that of the key's other tools; `None` when those
    /// did not fail.
    pub times: Option<f64>,
    /// One-sided p-value of "it fails no more often than the others": the
    /// binomial chance of as many of the key's failures.
    pub p: f64,
}

/// What a shape makes of the tools: failures and cumulative hazard (at scale 1)
/// of each, and the part of the log-likelihood that is the same for all rates.
pub(crate) type AtShape = (Vec<(f64, f64)>, f64);

/// The spread of the tools `names`, `at` giving them at a shape and restoration;
/// `r`: the restoration, `None` to fit it with the spread. `None` with fewer than
/// two tools that ran.
pub(crate) fn spread(
    names: &[(String, usize)],
    r: Option<f64>,
    at: impl Fn(f64, f64) -> AtShape,
) -> Option<ToolSpread> {
    // the likelihood `ll` at its best restoration, and that: a grid, then refined
    let over_r = |ll: &dyn Fn(f64) -> f64| {
        if let Some(r) = r {
            return (r, ll(r));
        }
        let grid: Vec<f64> = (0..6).map(|i| ll(f64::from(i) / 5.0)).collect();
        let i = argmax(grid.iter().copied());
        let near = i as f64 / 5.0;
        let x = golden((near - 0.2).max(0.0), (near + 0.2).min(1.0), 12, ll);
        let refined = ll(x);
        if refined > grid[i] { (x, refined) } else { (near, grid[i]) }
    };
    let alike = |k: f64| {
        let ll = |r: f64| {
            let (tools, rest) = at(k, r);
            rest + rates(&tools, 0.0)
        };
        over_r(&ll).1
    };
    // the best variance at a shape and restoration, 0 included
    let varied = |k: f64, r: f64| {
        let (tools, rest) = at(k, r);
        let ll = |x: f64| rates(&tools, exp(x));
        let (lo, hi) = (ln(SPREAD_RANGE.0), ln(SPREAD_RANGE.1));
        let step = (hi - lo) / 11.0;
        let i = argmax((0..12).map(|i| ll(lo + step * f64::from(i))));
        let x = lo + step * i as f64;
        let x = golden((x - step).max(lo), (x + step).min(hi), 25, ll);
        let (none, some) = (rates(&tools, 0.0), ll(x));
        if some > none { (exp(x), rest + some) } else { (0.0, rest + none) }
    };
    let apart = |k: f64| over_r(&|r| varied(k, r).1);
    if at(1.0, r.unwrap_or(0.0)).0.iter().filter(|t| t.1 > 0.0).count() < 2 {
        return None;
    }
    let (lo, hi) = (ln(SHAPE_RANGE.0), ln(SHAPE_RANGE.1));
    let one = alike(exp(golden(lo, hi, 30, |x| alike(exp(x)))));
    let x = golden(lo, hi, 30, |x| apart(exp(x)).1);
    let shape = exp(x);
    let (restoration, best) = apart(shape);
    let (variance, _) = varied(shape, restoration);
    let lr = 2.0 * (best - one);
    // a variance is not below 0: half the time the ratio is 1 when they are alike
    let p = if lr > 1e-9 { 0.5 * erfc((lr / 2.0).sqrt()) } else { 1.0 };
    let inside = |x: f64| apart(exp(x)).1 >= best - CHI2_HALF;
    let (tools, _) = at(shape, restoration);
    let (failures, hazard) = tools.iter().fold((0.0, 0.0), |s, t| (s.0 + t.0, s.1 + t.1));
    let shares = names.iter().zip(&tools).map(|((tool, log), &(n, a))| {
        let others = (failures - n) / (hazard - a);
        ToolShare {
            tool: tool.clone(),
            log: *log,
            failures: n as usize,
            expected_failures: py_round(failures * a / hazard, 2),
            times: (failures > n && a > 0.0 && hazard > a).then(|| py_round(n / a / others, 2)),
            p: py_round(at_least(n as usize, failures as usize, a / hazard), 9),
        }
    });
    Some(ToolSpread {
        p: py_round(p, 6),
        spread: py_round(variance.sqrt(), 3),
        shape: py_round(shape, 3),
        shape_ci95: [py_round(exp(bound_in(20, x, lo, inside)), 3), py_round(exp(bound_in(20, x, hi, inside)), 3)],
        restoration: py_round(restoration, 3),
        tools: shares.collect(),
    })
}

/// Log-likelihood of tools (failures n, hazard a) whose rates vary with variance
/// `w`, the common rate t the best one: sum over the tools of ln t^n + sum j < n
/// of ln(1 + w j) - (1 / w + n) ln(1 + w t a); at 0 ln t^n - t a.
fn rates(tools: &[(f64, f64)], w: f64) -> f64 {
    let (n, a) = tools.iter().fold((0.0, 0.0), |s, t| (s.0 + t.0, s.1 + t.1));
    if w == 0.0 {
        return n * ln(n / a) - n;
    }
    // n - sum (1 + w n) t a / (1 + w t a) falls in ln t: Newton's steps, kept
    // between the points where it was above and below 0
    let mut x = ln(n / a);
    let (mut lo, mut hi) = (f64::NEG_INFINITY, f64::INFINITY);
    for _ in 0..100 {
        let t = exp(x);
        let (value, fall) = tools.iter().fold((n, 0.0), |(value, fall), &(n, a)| {
            let of = 1.0 + w * t * a;
            let part = (1.0 + w * n) * t * a / of;
            (value - part, fall + part / of)
        });
        if value > 0.0 {
            lo = x
        } else {
            hi = x
        }
        let step = (value / fall).clamp(-2.0, 2.0);
        let next = if x + step > lo && x + step < hi { x + step } else { 0.5 * (lo + hi) };
        let moved = (next - x).abs();
        // both ends known by then, or a step of Newton's
        if !moved.is_finite() || moved < 1e-9 {
            break;
        }
        x = next;
    }
    let t = exp(x);
    // the terms ln(1 + w j), once per j for all the tools with more failures
    let most = tools.iter().fold(0, |m, t| m.max(t.0 as usize));
    let mut above = vec![0.0; most.max(1)];
    tools.iter().filter(|t| t.0 > 0.0).for_each(|t| above[t.0 as usize - 1] += 1.0);
    let (mut more, mut count) = (0.0, 0.0);
    for j in (1..most).rev() {
        count += above[j];
        more += count * ln(1.0 + w * j as f64);
    }
    n * ln(t) + more - tools.iter().map(|&(n, a)| (1.0 / w + n) * ln(1.0 + w * t * a)).sum::<f64>()
}

/// Probability that of `n` failures at least `k` fall on a tool with the share `q`.
fn at_least(k: usize, n: usize, q: f64) -> f64 {
    if k == 0 || q >= 1.0 {
        return 1.0;
    }
    if q <= 0.0 {
        return 0.0;
    }
    let mut term = k as f64 * ln(q) + (n - k) as f64 * ln(1.0 - q);
    term += (1..=k).map(|j| ln((n - k + j) as f64 / j as f64)).sum::<f64>();
    let mut sum = 0.0;
    for j in k..=n {
        sum += exp(term);
        term += ln((n - j).max(1) as f64 / (j + 1) as f64 * q / (1.0 - q));
    }
    sum.min(1.0)
}

/// A tool that fails more often than the others of its key.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct FrequentFailer {
    /// Its key.
    pub key: String,
    /// The tool against the others.
    #[serde(flatten)]
    pub share: ToolShare,
}

/// The tools of `fits` that fail more often than the others of their key, the
/// surest first: at most `alpha` is the chance to name any tool when all fail
/// alike (Holm's method over all tools of all fits). A few bad tools among many
/// are found, not many among few: they are part of what the others are held to.
pub fn frequent_failers<'a>(fits: impl IntoIterator<Item = &'a FailureFit>, alpha: f64) -> Vec<FrequentFailer> {
    let shares = fits.into_iter().flat_map(|f| {
        let tools = f.tool_spread.iter().flat_map(|s| &s.tools);
        tools.map(|t| FrequentFailer { key: f.key.clone(), share: t.clone() })
    });
    let mut all: Vec<FrequentFailer> = shares.collect();
    all.sort_by(|a, b| a.share.p.total_cmp(&b.share.p));
    let n = all.len();
    let named = all.iter().enumerate().take_while(|(i, f)| f.share.p * ((n - i) as f64) < alpha).count();
    all.truncate(named);
    all
}

/// The tools set apart: (log, tool) -> what they were named for.
pub(crate) type Apart = BTreeMap<(usize, String), FrequentFailer>;

/// The key of a tool set apart, one of its own.
pub(crate) fn own_key(f: &FrequentFailer, logs: usize) -> String {
    let ToolShare { tool, log, .. } = &f.share;
    if logs > 1 { format!("{}/{tool}#{log}", f.key) } else { format!("{}/{tool}", f.key) }
}

/// The fits of `fit` with the tools that fail more often than the others in keys
/// of their own, fitted again until no more are named: a very bad tool hides a
/// bad one. `fit` takes the tools set apart and the keys wanted (`None`: all),
/// `of` gives a result's failure model.
pub(crate) fn set_apart<T>(
    logs: usize,
    alpha: f64,
    fit: impl Fn(&Apart, Option<&BTreeSet<String>>) -> Result<Vec<T>, AnalyticsError>,
    of: impl Fn(&T) -> &FailureFit,
) -> Result<Vec<T>, AnalyticsError> {
    let mut apart = Apart::new();
    let mut fits = fit(&apart, None)?;
    loop {
        let named = frequent_failers(fits.iter().map(&of), alpha);
        if named.is_empty() {
            return Ok(fits);
        }
        let mut again = BTreeSet::new();
        for f in named {
            again.extend([f.key.clone(), own_key(&f, logs)]);
            apart.insert((f.share.log, f.share.tool.clone()), f);
        }
        // a tool takes the restoration of those it left, which are fitted again
        let own: Vec<String> = apart.values().filter(|f| again.contains(&f.key)).map(|f| own_key(f, logs)).collect();
        again.extend(own);
        fits.retain(|f| !again.contains(&of(f).key));
        fits.extend(fit(&apart, Some(&again))?);
        fits.sort_by(|a, b| of(a).key.cmp(&of(b).key));
    }
}

#[cfg(test)]
mod tests {
    use super::{at_least, rates};

    #[test]
    fn the_binomial_tail_is_the_sum_of_its_terms() {
        assert!((at_least(2, 3, 0.5) - 0.5).abs() < 1e-12);
        assert!((at_least(1, 10, 0.1) - (1.0 - 0.9f64.powi(10))).abs() < 1e-12);
        assert!((at_least(4, 4, 0.1) - 1e-4).abs() < 1e-15);
        assert_eq!((at_least(0, 5, 0.3), at_least(3, 5, 0.0), at_least(3, 5, 1.0)), (1.0, 0.0, 1.0));
        assert!((at_least(5000, 10_000, 0.5) - 0.504).abs() < 1e-3);
    }

    #[test]
    fn a_small_variance_is_none() {
        let tools = [(3.0, 2.0), (5.0, 7.0), (0.0, 1.0)];
        assert!((rates(&tools, 1e-7) - rates(&tools, 0.0)).abs() < 1e-5);
        // at the best common rate, for any variance: against a fine grid of it
        for w in [0.01, 1.0, 50.0] {
            let at = |t: f64| {
                let of = |&(n, a): &(f64, f64)| {
                    (0..n as usize).map(|j| (1.0 + w * j as f64).ln()).sum::<f64>()
                        - (1.0 / w + n) * (w * t * a).ln_1p()
                };
                8.0 * t.ln() + tools.iter().map(of).sum::<f64>()
            };
            let best = (-6000..6000).map(|i| at((f64::from(i) / 1000.0).exp())).fold(f64::NEG_INFINITY, f64::max);
            assert!((rates(&tools, w) - best).abs() < 1e-5, "{w}");
        }
    }
}
