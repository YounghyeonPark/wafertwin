//! Repair times fitted to an event stream: one usual kind of repair, or a
//! second, much longer one after failures that damage the tool, as the
//! simulator's `EquipmentType::major_failure`.
//!
//! The repairs of a key are lognormal or exponential. With major ones they
//! are a mixture of two such distributions with the same coefficient of
//! variation; the Bayesian information criterion chooses among the four. The
//! age from which failures can be major ones comes last: the likelihood of
//! each age, the two kinds of repair staying as fitted.
//!
//! With a known mean of the major repairs (`FitOptions::major_mttr_h`) there
//! are always two kinds, the second one's mean fixed: what is left to fit is
//! how often they come, which may be never.

use serde::{Deserialize, Serialize};
use wafertwin_core::{EquipmentType, FailureDist, MajorFailure, RepairDist, ToolModel};
use wafertwin_numeric::math::{erfc, exp, ln, pow};
use wafertwin_numeric::{PyRandom, gamma, py_round};

use crate::FailureFit;
use crate::reliability::{CHI2_HALF, bound};

/// Repairs it takes at least.
const LEAST_REPAIRS: usize = 8;
/// Major repairs are at least this many times as long as the usual ones.
const LEAST_RATIO: f64 = 3.0;
/// Major repairs seen (expected number) at least.
const LEAST_MAJOR: f64 = 1.5;
/// Least standard deviation of the log repair hours: below it they are fixed.
const LEAST_SIGMA: f64 = 0.01;
/// Ages tried at most as the start of the major failures.
const MOST_AGES: usize = 400;
/// Draws of the major failures in [`majors_by_log`].
const DRAWS: u32 = 4_999;
/// The start age is kept when its [`MajorFit::from_age_p`] is below this.
const AGE_ALPHA: f64 = 0.05;

/// The repair times of one key ([`FailureFit::repairs`]).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct RepairFit {
    /// Their distribution, the major repairs' too.
    pub dist: RepairDist,
    /// Mean hours of a repair, without the major ones.
    pub mttr_h: f64,
    /// Coefficient of variation, the major repairs' too.
    pub cv: f64,
    /// The major failures; `None` when one kind of repair explains the hours.
    pub major: Option<MajorFit>,
}

/// Failures that damage the tool, as `EquipmentType::major_failure` has them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct MajorFit {
    /// Major failures seen (their expected number; can be 0 with a known repair time).
    pub failures: f64,
    /// Probability that a failure at or past `from_age_h` is a major one.
    pub probability: f64,
    /// Its 95 % profile-likelihood interval.
    pub probability_ci95: [f64; 2],
    /// Mean hours of a major repair.
    pub mttr_h: f64,
    /// Its 95 % interval; both ends `mttr_h` when that was known.
    pub mttr_ci95: [f64; 2],
    /// Age of the tool from which failures are major ones, hours; 0 when the
    /// failures do not show one (`from_age_p` of 0.05 or more).
    pub from_age_h: f64,
    /// Its 95 % interval (from the likelihood of each age, all ages alike
    /// before the data); with a `from_age_h`. It takes the ages as they are:
    /// the PMs' restoration, where fitted, moves them all, and that
    /// uncertainty is not in it.
    pub from_age_ci95: Option<[f64; 2]>,
    /// How well damage at random (from age 0) explains that the younger
    /// failures were no major ones: its likelihood relative to the best
    /// start age's, about the p-value of a start age.
    pub from_age_p: f64,
}

impl MajorFit {
    /// The probability and mean repair hours at `bound`: the pair at the end
    /// of the 95 % interval of their product, the hours of major repair a
    /// failure costs on average. Each moves by its own share of the
    /// uncertainty (on the log scale, the two errors independent), so
    /// neither goes as far as the end of its own interval. With known repair
    /// hours it is the end of the probability's interval, which can be 0.
    #[must_use]
    pub fn at(&self, bound: Bound) -> (f64, f64) {
        let end = match bound {
            Bound::Fitted => return (self.probability, self.mttr_h),
            Bound::Low => 0,
            Bound::High => 1,
        };
        if self.mttr_ci95[0] == self.mttr_ci95[1] {
            return (self.probability_ci95[end], self.mttr_h);
        }
        // an interval can start at 0 once rounded
        let p = ln(self.probability_ci95[end].max(1e-4) / self.probability);
        let h = ln(self.mttr_ci95[end].max(0.01) / self.mttr_h);
        let both = (p * p + h * h).sqrt();
        if both == 0.0 {
            return (self.probability, self.mttr_h);
        }
        let share = |of: f64| exp(of * of.abs() / both);
        (py_round(self.probability * share(p), 4).clamp(1e-4, 1.0), py_round(self.mttr_h * share(h), 2).max(0.01))
    }
}

/// Two kinds of repair; `log`: lognormal with means `m` of the log hours.
#[derive(Clone, Copy)]
struct Kinds {
    log: bool,
    m: [f64; 2],
    sigma: f64,
    p: f64,
    ll: f64,
}

impl Kinds {
    /// Log density of `h` hours after repair kind `k`, but for a term both kinds share.
    fn ld(&self, h: f64, k: usize) -> f64 {
        if self.log {
            let z = (ln(h) - self.m[k]) / self.sigma;
            -0.5 * z * z
        } else {
            -h / self.m[k] - ln(self.m[k])
        }
    }

    fn mean(&self, k: usize) -> f64 {
        if self.log { exp(self.m[k] + 0.5 * self.sigma * self.sigma) } else { self.m[k] }
    }

    fn cv(&self) -> f64 {
        if self.log { (exp(self.sigma * self.sigma) - 1.0).sqrt() } else { 1.0 }
    }
}

/// Density ratio of a major repair to a usual one (capped: products stay finite).
fn ratio(k: &Kinds, h: f64) -> f64 {
    exp((k.ld(h, 1) - k.ld(h, 0)).min(600.0))
}

/// The most likely kinds given each repair's chance `z` of being a major
/// one; `known`: the major repairs' mean hours.
fn kinds(log: bool, hours: &[f64], z: &[f64], old: &[bool], known: Option<f64>) -> Kinds {
    let n = hours.len() as f64;
    let major = z.iter().sum::<f64>();
    let x = |h: f64| if log { ln(h) } else { h };
    let mut m = [0.0; 2];
    for (&h, &z) in hours.iter().zip(z) {
        m[0] += (1.0 - z) * x(h);
        m[1] += z * x(h);
    }
    m[0] /= (n - major).max(1e-300);
    m[1] /= major.max(1e-300);
    let mut sigma = 0.0;
    if log {
        for (&h, &z) in hours.iter().zip(z) {
            sigma += (1.0 - z) * pow(x(h) - m[0], 2.0) + z * pow(x(h) - m[1], 2.0);
        }
        sigma = (sigma / n).sqrt().max(LEAST_SIGMA);
    }
    if let Some(h) = known {
        // the mean fixed, the spread is the likelihood's given it: the root of
        // s^2 (1 + q s^2 / 4) = v, v the spread around ln h, q the major share
        m[1] = h;
        if log {
            let (q, mut v) = (major / n, 0.0);
            for (&x_h, &z) in hours.iter().zip(z) {
                v += (1.0 - z) * pow(ln(x_h) - m[0], 2.0) + z * pow(ln(x_h) - ln(h), 2.0);
            }
            v /= n;
            sigma = (2.0 * v / (1.0 + (1.0 + q * v).sqrt())).sqrt().max(LEAST_SIGMA);
            m[1] = ln(h) - 0.5 * sigma * sigma;
        }
    }
    let p = major / old.iter().filter(|&&o| o).count().max(1) as f64;
    Kinds { log, m, sigma, p: p.min(1.0), ll: f64::NEG_INFINITY }
}

/// Chances of being a major repair, and the log-likelihood.
fn chances(k: &Kinds, hours: &[f64], old: &[bool], z: &mut [f64]) -> f64 {
    let mut ll = 0.0;
    for i in 0..hours.len() {
        let h = hours[i];
        // the density's terms that both kinds share
        if k.log {
            ll -= ln(h * k.sigma) + 0.5 * ln(2.0 * std::f64::consts::PI);
        }
        ll += k.ld(h, 0);
        z[i] = 0.0;
        if old[i] {
            let w = k.p * ratio(k, h);
            let all = 1.0 - k.p + w;
            z[i] = w / all;
            ll += ln(all.max(1e-300));
        }
    }
    ll
}

/// Expectation-maximisation from the chances `z`.
fn climb(log: bool, hours: &[f64], old: &[bool], mut z: Vec<f64>, known: Option<f64>) -> Kinds {
    let mut last = f64::NEG_INFINITY;
    let mut k = kinds(log, hours, &z, old, known);
    for _ in 0..300 {
        k.ll = chances(&k, hours, old, &mut z);
        if k.ll - last < 1e-8 {
            break;
        }
        last = k.ll;
        let ll = k.ll;
        k = Kinds { ll, ..kinds(log, hours, &z, old, known) };
    }
    k.ll = chances(&k, hours, old, &mut z);
    k
}

/// The best two kinds, major repairs being possible where `old`; `None`
/// when the longer kind is not a minority several times as long. With a
/// `known` mean of the longer kind it may be as rare or frequent as it likes.
fn two_kinds(log: bool, hours: &[f64], old: &[bool], known: Option<f64>) -> Option<Kinds> {
    let n = hours.len();
    let mut order: Vec<usize> = (0..n).filter(|&i| old[i]).collect();
    order.sort_by(|&a, &b| hours[b].total_cmp(&hours[a]));
    [0.02, 0.05, 0.1, 0.2, 0.4]
        .iter()
        .map(|q| {
            let mut z = vec![0.0; n];
            let top = ((q * n as f64).ceil() as usize).max(2).min(order.len());
            order[..top].iter().for_each(|&i| z[i] = 1.0);
            climb(log, hours, old, z, known)
        })
        .filter(|k| {
            let major = k.p * old.iter().filter(|&&o| o).count() as f64;
            k.mean(1) >= LEAST_RATIO * k.mean(0) && (known.is_some() || major >= LEAST_MAJOR && major < 0.5 * n as f64)
        })
        .max_by(|a, b| a.ll.total_cmp(&b.ll))
}

/// The most likely probability given the density ratios `w`, and the
/// log-likelihood's part that depends on it.
fn best_p(w: &[f64]) -> (f64, f64) {
    let slope = |p: f64| w.iter().map(|w| (w - 1.0) / (1.0 + p * (w - 1.0))).sum::<f64>();
    let (mut lo, mut hi) = (0.0, 1.0);
    for _ in 0..40 {
        let m = 0.5 * (lo + hi);
        if slope(m) > 0.0 { lo = m } else { hi = m }
    }
    let p = 0.5 * (lo + hi);
    (p, part(w, p))
}

fn part(w: &[f64], p: f64) -> f64 {
    w.iter().map(|w| ln((1.0 + p * (w - 1.0)).max(1e-300))).sum()
}

/// The start age: its mean and 95 % interval over the likelihood of each
/// age, and the likelihood of age 0 relative to the best. `seen` in order of age.
fn start_age(k: &Kinds, seen: &[(f64, f64)]) -> (f64, [f64; 2], f64) {
    let w: Vec<f64> = seen.iter().map(|s| ratio(k, s.1)).collect();
    let step = seen.len().div_ceil(MOST_AGES);
    // failures from `i` on can be major ones: a start in (age before, age of i]
    let mut spans: Vec<(f64, f64, f64)> = Vec::new();
    let mut from = 0.0;
    for i in (0..seen.len()).step_by(step) {
        if i == 0 || seen[i].0 > from {
            spans.push((from, seen[i].0, best_p(&w[i..]).1));
            from = seen[i].0;
        }
    }
    let best = spans.iter().map(|s| s.2).fold(f64::NEG_INFINITY, f64::max);
    let mass = |s: &(f64, f64, f64)| (s.1 - s.0) * exp(s.2 - best);
    let total = spans.iter().map(mass).sum::<f64>();
    let mean = spans.iter().map(|s| mass(s) * 0.5 * (s.0 + s.1)).sum::<f64>() / total;
    let at = |q: f64| {
        let mut left = q * total;
        for s in &spans {
            if left <= mass(s) && mass(s) > 0.0 {
                return s.0 + (s.1 - s.0) * left / mass(s);
            }
            left -= mass(s);
        }
        from
    };
    (mean, [at(0.025), at(0.975)], exp(spans[0].2 - best))
}

/// The repairs of one key, `(age, hours)` in order of age; `known`: the
/// mean hours of a major repair.
pub(crate) fn fit_repairs(seen: &[(f64, f64)], known: Option<f64>) -> Option<RepairFit> {
    let seen: Vec<(f64, f64)> = seen.iter().copied().filter(|s| s.1 > 0.0).collect();
    let n = seen.len();
    if n < LEAST_REPAIRS {
        return None;
    }
    let hours: Vec<f64> = seen.iter().map(|s| s.1).collect();
    let mut old = vec![true; n];
    let mut best: Option<(f64, bool, Kinds)> = None;
    for log in [true, false] {
        let one = Kinds { p: 0.0, ..climb(log, &hours, &vec![false; n], vec![0.0; n], None) };
        let shape = f64::from(u8::from(log));
        for (k, parameters) in [(Some(one), 1.0 + shape), (two_kinds(log, &hours, &old, known), 3.0 + shape)] {
            let Some(k) = k else { continue };
            let bic = parameters * ln(n as f64) - 2.0 * k.ll;
            // known major repairs exist: one kind is only what is left without two
            let two = known.is_some() && parameters > 2.5;
            if best.as_ref().is_none_or(|b| (two, -bic) > (b.1, -b.0)) {
                best = Some((bic, two, k));
            }
        }
    }
    let (_, two, mut k) = best?;
    let mut major = None;
    if k.p > 0.0 || two {
        let (mean, ci, p0) = start_age(&k, &seen);
        let aged = p0 < AGE_ALPHA;
        if aged {
            old = seen.iter().map(|s| s.0 >= mean).collect();
            k = two_kinds(k.log, &hours, &old, known).unwrap_or(k);
        }
        let w: Vec<f64> = hours.iter().zip(&old).filter(|x| *x.1).map(|x| ratio(&k, *x.0)).collect();
        let (p, top) = best_p(&w);
        let inside = |p: f64| part(&w, p) >= top - CHI2_HALF;
        let failures = p * w.len() as f64;
        let mttr = known.unwrap_or(k.mean(1));
        let off = exp(1.96 * if k.log { k.sigma } else { 1.0 } / failures.sqrt());
        major = Some(MajorFit {
            failures: py_round(failures, 1),
            probability: py_round(p, 4).max(if known.is_some() { 0.0 } else { 1e-4 }),
            probability_ci95: [py_round(bound(p, 0.0, inside), 4), py_round(bound(p, 1.0, inside), 4)],
            mttr_h: py_round(mttr, 2),
            mttr_ci95: match known {
                Some(h) => [py_round(h, 2); 2],
                None => [py_round(mttr / off, 2), py_round(mttr * off, 2)],
            },
            from_age_h: if aged { py_round(mean, 1) } else { 0.0 },
            from_age_ci95: aged.then(|| ci.map(|a| py_round(a, 1))),
            from_age_p: py_round(p0, 6),
        });
    }
    let fixed = k.log && k.sigma <= LEAST_SIGMA;
    let dist = match (fixed, k.log) {
        (true, _) => RepairDist::Fixed,
        (_, true) => RepairDist::Lognormal,
        _ => RepairDist::Exponential,
    };
    Some(RepairFit { dist, mttr_h: py_round(k.mean(0), 3), cv: if fixed { 0.0 } else { py_round(k.cv(), 3) }, major })
}

/// The major failures of several logs against each other.
pub(crate) struct MajorsByLog {
    /// Per log: repairs taken for major ones, and the least age at one.
    pub logs: Vec<(usize, Option<f64>)>,
    /// p-value of one probability and start age for all; with two or more.
    pub p: Option<f64>,
}

/// Whether the major failures of `fit` are as likely, from the same age, in
/// all `logs` (their repairs, `(age, hours)`). A repair is a major one from
/// the hours at which `fit` makes both kinds equally likely. The statistic is
/// the likelihood ratio of a probability and start age per log against one of
/// each for all; its distribution is drawn from `fit` at the ages seen, so
/// logs whose tools reach other ages (other PMs) are not taken for different.
pub(crate) fn majors_by_log(logs: &[Vec<(f64, f64)>], fit: &RepairFit) -> Option<MajorsByLog> {
    let m = fit.major.as_ref()?;
    let (p, usual, long) = (m.probability, fit.mttr_h, m.mttr_h);
    let odds = ln((1.0 - p).max(1e-3) / p.max(1e-3));
    // the cut, and the chance that a usual and a major repair are past it
    let (cut, past) = match fit.dist {
        RepairDist::Exponential => {
            let cut = ((odds + ln(long / usual)) / (1.0 / usual - 1.0 / long)).max(0.0);
            (cut, [usual, long].map(|mean| exp(-cut / mean)))
        }
        RepairDist::Lognormal if fit.cv > 0.0 => {
            let var = ln(1.0 + fit.cv * fit.cv);
            let mu = [usual, long].map(|mean| ln(mean) - var / 2.0);
            let x = 0.5 * (mu[0] + mu[1]) + var * odds / (mu[1] - mu[0]);
            (exp(x), mu.map(|mu| 0.5 * erfc((x - mu) / (2.0 * var).sqrt())))
        }
        _ => ((usual * long).sqrt(), [0.0, 1.0]),
    };
    let ages: Vec<Vec<f64>> = logs.iter().map(|l| l.iter().map(|s| s.0).collect()).collect();
    let seen: Vec<Vec<bool>> = logs.iter().map(|l| l.iter().map(|s| s.1 >= cut).collect()).collect();
    let count = |s: &[bool]| s.iter().filter(|&&x| x).count();
    let mut out = MajorsByLog { logs: Vec::new(), p: None };
    for (a, s) in ages.iter().zip(&seen) {
        out.logs.push((count(s), a.iter().zip(s).filter(|x| *x.1).map(|x| *x.0).reduce(f64::min)));
    }
    let total: usize = out.logs.iter().map(|l| l.0).sum();
    if total < 2 || ages.iter().filter(|a| !a.is_empty()).count() < 2 {
        return Some(out);
    }
    let ratio = |s: &[Vec<bool>]| {
        let all = ages.iter().zip(s).flat_map(|(a, s)| a.iter().copied().zip(s.iter().copied()));
        ages.iter().zip(s).map(|(a, s)| step_ll(a.iter().copied().zip(s.iter().copied()))).sum::<f64>() - step_ll(all)
    };
    let least = ratio(&seen) - 1e-9;
    let [q0, q1] = past;
    let mut rng = PyRandom::new(0);
    let mut drawn = seen;
    let mut reached = 1;
    for _ in 0..DRAWS {
        for (s, a) in drawn.iter_mut().flatten().zip(ages.iter().flatten()) {
            let chance = if *a >= m.from_age_h { p * q1 + (1.0 - p) * q0 } else { q0 };
            *s = rng.random() < chance;
        }
        reached += u32::from(ratio(&drawn) >= least);
    }
    out.p = Some(f64::from(reached) / f64::from(DRAWS + 1));
    Some(out)
}

/// Log-likelihood of `(age, major)` at the best probability and start age:
/// the start is the least age at a major one, as every usual repair it leaves
/// below makes the rest more likely.
fn step_ll(seen: impl Iterator<Item = (f64, bool)> + Clone) -> f64 {
    let Some(from) = seen.clone().filter(|s| s.1).map(|s| s.0).reduce(f64::min) else { return 0.0 };
    let (mut major, mut usual) = (0.0, 0.0);
    for (age, is) in seen {
        if is {
            major += 1.0;
        } else if age >= from {
            usual += 1.0;
        }
    }
    let part = |n: f64| if n > 0.0 { n * ln(n / (major + usual)) } else { 0.0 };
    part(major) + part(usual)
}

/// [`apply_fit_at`] with the tools of `apart` (fits of tools set apart from
/// `fit`'s key, `FitOptions::set_apart`) in `EquipmentType::tools`, each as its
/// own fit found it.
pub fn apply_fits_at<'a>(
    eq: &EquipmentType,
    fit: &FailureFit,
    apart: impl IntoIterator<Item = &'a FailureFit>,
    alpha: f64,
    bound: Bound,
) -> EquipmentType {
    let mut out = apply_fit_at(eq, fit, alpha, bound);
    for f in apart {
        let Some(a) = &f.apart else { continue };
        let own = ToolModel::between(&out, &apply_fit_at(eq, f, alpha, bound));
        out.tools.insert(a.share.tool.clone(), own);
    }
    out
}

/// Which value of the major failures [`apply_fit_at`] takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum Bound {
    /// The lower end of the 95 % interval of what they cost
    /// ([`MajorFit::at`]).
    Low,
    /// As fitted.
    #[default]
    Fitted,
    /// Its upper end.
    High,
}

/// [`apply_fit_at`] the values fitted.
pub fn apply_fit(eq: &EquipmentType, fit: &FailureFit, alpha: f64) -> EquipmentType {
    apply_fit_at(eq, fit, alpha, Bound::Fitted)
}

/// `eq` failing and repaired as `fit` found it, for the simulator.
///
/// Its failures: Weibull with the fitted shape and scale, every PM plan
/// restoring the fitted restoration, when the tools age (`ageing_p` below
/// `alpha`); else random ones at the rate seen, the plans as they are. Its
/// repairs, with 8 or more seen: distribution, mean and coefficient of
/// variation, and `major_failure` (none when none was found). What was not
/// fitted stays as in `eq`.
///
/// With `bound` the major failures are as rare and short, or as frequent and
/// long, as the log leaves open: with a few of them seen, their share of the
/// repair hours is by far the least certain figure. Several types at the
/// same end at once are less likely than 5 %. The rest stays as fitted, the start age too, and a type
/// whose log shows no major failures has none at either end, unless their
/// repair hours were given (`FitOptions::major_mttr_h`): then the upper end
/// has as many as a log without any leaves possible.
///
/// `fit` speaks for every tool of the type: models of single tools
/// (`EquipmentType::tools`) go. [`apply_fits_at`] keeps those set apart.
pub fn apply_fit_at(eq: &EquipmentType, fit: &FailureFit, alpha: f64, bound: Bound) -> EquipmentType {
    let mut out = eq.of_tool("");
    match (fit.shape, fit.scale_h, fit.ageing_p) {
        (Some(k), Some(scale), Some(p)) if p < alpha => {
            out.failure_dist = FailureDist::Weibull;
            out.weibull_shape = k;
            out.mtbf_h = Some(py_round(scale * gamma(1.0 + 1.0 / k), 3));
            if let Some(r) = fit.restoration {
                for m in &mut out.pm {
                    m.as_good_as_new = false;
                    m.restoration = (r > 0.0).then_some(r);
                }
            }
        }
        _ if fit.failures > 0 && fit.exposure_h > 0.0 => {
            out.failure_dist = FailureDist::Exponential;
            out.mtbf_h = Some(py_round(fit.exposure_h / fit.failures as f64, 3));
        }
        _ => {}
    }
    if let Some(r) = &fit.repairs {
        out.repair_dist = r.dist;
        out.mttr_h = Some(r.mttr_h);
        out.repair_cv = r.cv;
        out.major_failure = r.major.as_ref().and_then(|m| {
            let (p, h) = m.at(bound);
            let mut v = MajorFailure::new(p, h);
            v.from_age_h = m.from_age_h;
            (p > 0.0).then_some(v)
        });
    }
    out
}
