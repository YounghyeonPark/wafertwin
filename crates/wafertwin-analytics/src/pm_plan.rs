//! PM intervals from fitted failure models ([`plan_pm`]).
//!
//! One tool's failure clock is run on as the simulator runs it: PMs every
//! `T` calendar hours, a failure down `mttr_h` and as good as new after its
//! repair, a PM down `pm_h` taking `restoration` of the virtual age (Kijima
//! type I), a PM due during a repair or another PM done right after it. The
//! failures are the fitted Weibull's, drawn given the age. The interval with
//! the highest availability wins over a grid and a golden-section polish,
//! every interval on the same random numbers.

use serde::{Deserialize, Serialize};
use wafertwin_numeric::PyRandom;
use wafertwin_numeric::math::{ln, pow};
use wafertwin_numeric::py_round;

use crate::{FailureFit, PmClock};

/// The PM to plan for one key and how to search for its interval.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct PmPlanOptions {
    /// Mean hours a failure keeps the tool down.
    pub mttr_h: f64,
    /// Hours a PM keeps the tool down.
    pub pm_h: f64,
    /// Share of the age the PM takes away (0..=1); `None`: the fit's, else 1.
    pub restoration: Option<f64>,
    /// The failure clock during PMs (as fitted).
    pub pm_clock: PmClock,
    /// PMs are planned only when the fit's `ageing_p` is below this.
    pub alpha: f64,
    /// Failure-scale lengths run per interval (more: less noise).
    pub cycles: u32,
    /// Seed of the random numbers (the same for every interval).
    pub seed: u64,
}

impl PmPlanOptions {
    /// A PM of `pm_h` hours on tools down `mttr_h` hours a failure; the
    /// rest default (alpha 0.05, 20,000 cycles, seed 0).
    #[must_use]
    pub fn new(mttr_h: f64, pm_h: f64) -> Self {
        Self { mttr_h, pm_h, restoration: None, pm_clock: PmClock::Stops, alpha: 0.05, cycles: 20_000, seed: 0 }
    }

    /// Returns the value after `f` changed it (the type is `#[non_exhaustive]`).
    #[must_use]
    pub fn with(mut self, f: impl FnOnce(&mut Self)) -> Self {
        f(&mut self);
        self
    }
}

/// What to do about one key's PM.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum PmAdvice {
    /// PM every `every_h`: it raises the availability.
    Pm,
    /// No PM: the tools age, but no interval beats running to failure.
    NoGain,
    /// No PM: the data show no wear-out (`ageing_p` at or above alpha).
    NoAgeing,
    /// No fit (fewer than 2 failures).
    NoFit,
}

/// A planned PM interval for one key.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct PmPlan {
    /// The fit's key.
    pub key: String,
    /// The advice.
    pub advice: PmAdvice,
    /// Hours between PMs (only with advice `pm`).
    pub every_h: Option<f64>,
    /// The restoration planned with.
    pub restoration: f64,
    /// Availability with that PM (without PM when there is none).
    pub availability: Option<f64>,
    /// Availability without PM.
    pub availability_without: Option<f64>,
    /// Failures per 1,000 up hours with the PM (without PM when there is none).
    pub failures_per_kh: Option<f64>,
    /// Failures per 1,000 up hours without PM.
    pub failures_per_kh_without: Option<f64>,
    /// The searched intervals: (hours, availability).
    pub curve: Vec<(f64, f64)>,
}

/// Plans the PM interval of one fitted key (see the module docs).
#[must_use]
pub fn plan_pm(fit: &FailureFit, options: &PmPlanOptions) -> PmPlan {
    let restoration = options.restoration.or(fit.restoration).unwrap_or(1.0).clamp(0.0, 1.0);
    let mut plan = PmPlan {
        key: fit.key.clone(),
        advice: PmAdvice::NoFit,
        every_h: None,
        restoration,
        availability: None,
        availability_without: None,
        failures_per_kh: None,
        failures_per_kh_without: None,
        curve: Vec::new(),
    };
    let (Some(k), Some(scale), Some(p)) = (fit.shape, fit.scale_h, fit.ageing_p) else { return plan };
    let model = Model { k, scale, restoration, options };
    let none = model.run(f64::INFINITY);
    plan.availability_without = Some(py_round(none.availability(), 6));
    plan.failures_per_kh_without = Some(py_round(none.failures_per_kh(), 4));
    plan.availability = plan.availability_without;
    plan.failures_per_kh = plan.failures_per_kh_without;
    if p >= options.alpha {
        plan.advice = PmAdvice::NoAgeing;
        return plan;
    }
    // grid: 0.05 to 5 scales, geometric
    const STEPS: usize = 60;
    let (lo, hi) = (ln(0.05 * scale), ln(5.0 * scale));
    let at = |i: usize| wafertwin_numeric::math::exp(lo + (hi - lo) * i as f64 / STEPS as f64);
    let runs: Vec<(f64, Run)> = (0..=STEPS).map(|i| (at(i), model.run(at(i)))).collect();
    plan.curve = runs.iter().map(|(t, r)| (py_round(*t, 2), py_round(r.availability(), 6))).collect();
    let i = (0..runs.len()).fold(0, |b, j| if runs[j].1.availability() > runs[b].1.availability() { j } else { b });
    let (a, b) = (ln(at(i.saturating_sub(1))), ln(at((i + 1).min(STEPS))));
    let x = golden(a, b, 30, |x| model.run(wafertwin_numeric::math::exp(x)).availability());
    let (mut every, mut best) = (wafertwin_numeric::math::exp(x), model.run(wafertwin_numeric::math::exp(x)));
    if best.availability() < runs[i].1.availability() {
        (every, best) = (runs[i].0, runs[i].1);
    }
    if best.availability() <= none.availability() {
        plan.advice = PmAdvice::NoGain;
        return plan;
    }
    plan.advice = PmAdvice::Pm;
    plan.every_h = Some(py_round(every, 2));
    plan.availability = Some(py_round(best.availability(), 6));
    plan.failures_per_kh = Some(py_round(best.failures_per_kh(), 4));
    plan
}

struct Model<'a> {
    k: f64,
    scale: f64,
    restoration: f64,
    options: &'a PmPlanOptions,
}

#[derive(Debug, Clone, Copy, Default)]
struct Run {
    up: f64,
    down: f64,
    failures: u32,
}

impl Run {
    fn availability(&self) -> f64 {
        self.up / (self.up + self.down)
    }

    fn failures_per_kh(&self) -> f64 {
        1000.0 * f64::from(self.failures) / self.up
    }
}

impl Model<'_> {
    /// Hours to failure at virtual age `age` for the unit exponential `e`.
    fn residual(&self, age: f64, e: f64) -> f64 {
        let h = pow(age / self.scale, self.k) + e;
        self.scale * pow(h, 1.0 / self.k) - age
    }

    /// One tool with PMs every `every` hours, for `cycles` x scale hours.
    fn run(&self, every: f64) -> Run {
        let o = self.options;
        let horizon = f64::from(o.cycles) * self.scale;
        let mut rng = PyRandom::new(o.seed);
        let mut draw = || -ln(1.0 - rng.random());
        let mut out = Run::default();
        let (mut t, mut age, mut next) = (0.0, 0.0, every);
        let mut left = self.residual(0.0, draw());
        while t < horizon {
            if t + left < next {
                // failure, repair, as good as new
                t += left;
                out.up += left;
                out.failures += 1;
                t += o.mttr_h;
                out.down += o.mttr_h;
                age = 0.0;
                left = self.residual(0.0, draw());
                skip_missed(&mut next, every, t);
                continue;
            }
            let up = (next - t).max(0.0);
            t += up;
            out.up += up;
            age += up;
            left -= up;
            // the PM
            t += o.pm_h;
            out.down += o.pm_h;
            let mut failed = false;
            if o.pm_clock == PmClock::Runs {
                if left <= o.pm_h {
                    // due in the PM: shows at its end
                    failed = true;
                } else {
                    age += o.pm_h;
                }
            }
            if failed {
                out.failures += 1;
                t += o.mttr_h;
                out.down += o.mttr_h;
                age = 0.0;
            } else {
                age *= 1.0 - self.restoration;
            }
            left = self.residual(age, draw());
            next += every;
            skip_missed(&mut next, every, t);
        }
        out
    }
}

/// PMs due while the tool was down count once: the last of them is done
/// right away (the simulator queues a due PM once).
fn skip_missed(next: &mut f64, every: f64, t: f64) {
    while *next + every <= t {
        *next += every;
    }
}

/// Golden-section search for the maximum of `f` on `[lo, hi]`.
fn golden(mut lo: f64, mut hi: f64, iterations: usize, f: impl Fn(f64) -> f64) -> f64 {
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
