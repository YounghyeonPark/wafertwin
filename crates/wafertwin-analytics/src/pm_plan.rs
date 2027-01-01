//! PM intervals from fitted failure models ([`plan_pm`]).
//!
//! One tool's failure clock is run on as the simulator runs it: PMs every
//! `T` calendar hours, a failure down `mttr_h` and as good as new after its
//! repair, a PM down `pm_h` taking `restoration` of the virtual age (Kijima
//! type I), a PM due during a repair or another PM done right after it. The
//! failures are the fitted Weibull's, drawn given the age. The interval with
//! the highest availability wins over a grid and a golden-section polish,
//! every interval on the same random numbers.
//!
//! With [`PmPlanOptions::group`] the interval is that of a whole tool group:
//! the one with the shortest mean wait of its work, as tools down at the
//! same time cost more than one after another, and a long stop more than
//! short ones of the same hours. The group's tools run side by side as above,
//! and jobs arrive at random, or more evenly ([`PmGroup::variation`]); the mean work waiting `w` follows
//! `dw/dt = work - tools up + v / w`, `v` half the variance of the work that
//! arrives in an hour: it settles at a queue's mean where the tools up can
//! keep up, and grows where they cannot. What that gives above tools never
//! down is added to the wait on those (Sakasegawa's approximation for random
//! arrivals of equal jobs). Repairs then vary as [`FailureFit::repairs`] found,
//! major failures included: one long stop makes more wait than two short ones.

use serde::{Deserialize, Serialize};
use wafertwin_numeric::math::{exp, ln, pow};
use wafertwin_numeric::{PyRandom, py_round};

use wafertwin_core::RepairDist;

use crate::{FailureFit, PmClock};

/// The tool group a PM is planned for ([`PmPlanOptions::group`]).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct PmGroup {
    /// Tools that share the work.
    pub tools: u32,
    /// Share of the tools' calendar time their work takes (0..1), the same
    /// with any PM.
    pub load: f64,
    /// Mean hours of a job.
    pub job_h: f64,
    /// The tools do their PMs at the same time; else spread over the interval.
    #[serde(default)]
    pub together: bool,
    /// How unevenly the jobs come: the variance of their number over its mean
    /// in the long run; 1 at random (the default), less when releases and the tools before
    /// keep them apart.
    #[serde(default = "at_random")]
    pub variation: f64,
}

fn at_random() -> f64 {
    1.0
}

impl PmGroup {
    /// `tools` tools busy for `load` of the time with jobs of `job_h` hours that come at random, their PMs spread.
    #[must_use]
    pub fn new(tools: u32, load: f64, job_h: f64) -> Self {
        Self { tools, load, job_h, together: false, variation: 1.0 }
    }

    /// Whether it can be planned for: a tool or more, and a finite load
    /// not below 0, job hours above 0 and a variation not below 0.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        self.tools > 0
            && self.load >= 0.0
            && self.load.is_finite()
            && self.job_h > 0.0
            && self.job_h.is_finite()
            && self.variation >= 0.0
            && self.variation.is_finite()
    }
}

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
    /// Failure-scale lengths run per interval (more: less noise); a quarter of
    /// them, over all its tools, with a group.
    pub cycles: u32,
    /// Seed of the random numbers (the same for every interval).
    pub seed: u64,
    /// Plan for the shortest wait of this group's work instead of one tool's
    /// availability ([`PmGroup::is_valid`], else ignored).
    pub group: Option<PmGroup>,
}

impl PmPlanOptions {
    /// A PM of `pm_h` hours on tools down `mttr_h` hours a failure; the
    /// rest default (alpha 0.05, 20,000 cycles, seed 0).
    #[must_use]
    pub fn new(mttr_h: f64, pm_h: f64) -> Self {
        Self {
            mttr_h,
            pm_h,
            restoration: None,
            pm_clock: PmClock::Stops,
            alpha: 0.05,
            cycles: 20_000,
            seed: 0,
            group: None,
        }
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
    /// PM every `every_h`: it raises the availability (of a group: shortens the wait).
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
    /// The group planned for ([`PmPlanOptions::group`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<PmGroup>,
    /// Estimated mean hours the group's work waits with the PM (without PM when
    /// there is none); `None`: the tools cannot keep up with it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wait_h: Option<f64>,
    /// The same without PM.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wait_h_without: Option<f64>,
    /// The searched intervals with a group: (hours, wait).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub wait_curve: Vec<(f64, Option<f64>)>,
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
        group: options.group.filter(PmGroup::is_valid),
        wait_h: None,
        wait_h_without: None,
        wait_curve: Vec::new(),
    };
    let (Some(k), Some(scale), Some(p)) = (fit.shape, fit.scale_h, fit.ageing_p) else { return plan };
    let model = Model {
        k,
        scale,
        restoration,
        options,
        group: plan.group,
        repairs: plan.group.and_then(|_| Repairs::of(fit, options.mttr_h)),
    };
    let none = model.run(f64::INFINITY);
    plan.availability_without = Some(py_round(none.availability(), 6));
    plan.failures_per_kh_without = Some(py_round(none.failures_per_kh(), 4));
    plan.availability = plan.availability_without;
    plan.failures_per_kh = plan.failures_per_kh_without;
    plan.wait_h_without = none.wait_h();
    plan.wait_h = plan.wait_h_without;
    if p >= options.alpha {
        plan.advice = PmAdvice::NoAgeing;
        return plan;
    }
    // grid: 0.05 to 5 scales, geometric
    const STEPS: usize = 60;
    let (lo, hi) = (ln(0.05 * scale), ln(5.0 * scale));
    let at = |i: usize| exp(lo + (hi - lo) * i as f64 / STEPS as f64);
    let runs: Vec<(f64, Run)> = (0..=STEPS).map(|i| (at(i), model.run(at(i)))).collect();
    plan.curve = runs.iter().map(|(t, r)| (py_round(*t, 2), py_round(r.availability(), 6))).collect();
    if plan.group.is_some() {
        plan.wait_curve = runs.iter().map(|(t, r)| (py_round(*t, 2), r.wait_h())).collect();
    }
    let i = (0..runs.len()).fold(0, |b, j| if runs[j].1.merit() > runs[b].1.merit() { j } else { b });
    let (a, b) = (ln(at(i.saturating_sub(1))), ln(at((i + 1).min(STEPS))));
    let x = golden(a, b, if plan.group.is_some() { 12 } else { 30 }, |x| model.run(exp(x)).merit());
    let (mut every, mut best) = (exp(x), model.run(exp(x)));
    if best.merit() < runs[i].1.merit() {
        (every, best) = (runs[i].0, runs[i].1);
    }
    if best.merit() <= none.merit() {
        plan.advice = PmAdvice::NoGain;
        return plan;
    }
    plan.advice = PmAdvice::Pm;
    plan.every_h = Some(py_round(every, 2));
    plan.availability = Some(py_round(best.availability(), 6));
    plan.failures_per_kh = Some(py_round(best.failures_per_kh(), 4));
    plan.wait_h = best.wait_h();
    plan
}

/// Hours of wait that count as not keeping up.
const LONGEST_WAIT: f64 = 1e6;
/// Failure scales each tool of a group runs at least.
const LEAST_CYCLES: f64 = 200.0;
/// Apart from the seeds of the tools' failures.
const REPAIR_SEED: u64 = 1 << 32;

struct Model<'a> {
    k: f64,
    scale: f64,
    restoration: f64,
    options: &'a PmPlanOptions,
    group: Option<PmGroup>,
    /// How repairs vary (`None`: all take `mttr_h`).
    repairs: Option<Repairs>,
}

/// Repair hours as fitted, scaled to the mean planned with.
struct Repairs {
    exponential: bool,
    /// Lognormal's sigma.
    sigma: f64,
    usual_h: f64,
    /// Hours, probability and least age of a major failure.
    major: Option<(f64, f64, f64)>,
}

impl Repairs {
    fn of(fit: &FailureFit, mttr_h: f64) -> Option<Self> {
        let r = fit.repairs.as_ref().filter(|_| mttr_h > 0.0)?;
        let share = |m: &crate::MajorFit| (m.failures / fit.failures.max(1) as f64).min(1.0);
        let mean = r.mttr_h + r.major.as_ref().map_or(0.0, |m| share(m) * (m.mttr_h - r.mttr_h));
        let by = mttr_h / mean;
        (by.is_finite() && by > 0.0).then(|| Self {
            exponential: r.dist == RepairDist::Exponential,
            sigma: ln(1.0 + pow(r.cv, 2.0)).sqrt(),
            usual_h: by * r.mttr_h,
            major: r.major.as_ref().map(|m| (by * m.mttr_h, m.probability, m.from_age_h)),
        })
    }

    /// Hours of the repair of a tool that failed at `age`.
    fn draw(&self, age: f64, rng: &mut PyRandom) -> f64 {
        let (kind, unit) = (rng.random(), rng.normalvariate(0.0, 1.0));
        let mean = match self.major {
            Some((hours, p, from)) if age >= from && kind < p => hours,
            _ => self.usual_h,
        };
        if self.exponential {
            // as far out as the normal draw
            let above = 0.5 * wafertwin_numeric::math::erfc(unit / std::f64::consts::SQRT_2);
            return -mean * ln(above.max(f64::MIN_POSITIVE));
        }
        mean * exp(self.sigma * unit - 0.5 * self.sigma * self.sigma)
    }
}

#[derive(Debug, Clone, Copy, Default)]
struct Run {
    up: f64,
    down: f64,
    failures: u32,
    /// With a group: mean hours its work waits; infinite when it cannot keep up.
    wait: Option<f64>,
}

impl Run {
    fn availability(&self) -> f64 {
        self.up / (self.up + self.down)
    }

    fn failures_per_kh(&self) -> f64 {
        1000.0 * f64::from(self.failures) / self.up
    }

    fn wait_h(&self) -> Option<f64> {
        self.wait.filter(|w| w.is_finite()).map(|w| py_round(w, 4))
    }

    /// What the best interval has most of: availability, or a short wait; a
    /// group that cannot keep up needs availability first.
    fn merit(&self) -> f64 {
        match self.wait {
            None => self.availability(),
            Some(w) if w < LONGEST_WAIT => -w,
            Some(_) => self.availability() - 1.0 - LONGEST_WAIT,
        }
    }
}

impl Model<'_> {
    /// Hours to failure at virtual age `age` for the unit exponential `e`.
    fn residual(&self, age: f64, e: f64) -> f64 {
        let h = pow(age / self.scale, self.k) + e;
        self.scale * pow(h, 1.0 / self.k) - age
    }

    /// PMs every `every` hours on one tool for `cycles` x scale hours, or
    /// on a group for a quarter of that in tool hours.
    fn run(&self, every: f64) -> Run {
        let o = self.options;
        let cycles = f64::from(o.cycles);
        let Some(g) = self.group else { return self.tool(every, every, o.seed, cycles * self.scale, |_, _| {}) };
        let n = f64::from(g.tools);
        let horizon = (0.25 * cycles / n).max(LEAST_CYCLES) * self.scale;
        let mut out = Run::default();
        let mut ends: Vec<(f64, f64)> = Vec::new();
        for k in 0..g.tools {
            let first = if g.together || every.is_infinite() { every } else { every * f64::from(k + 1) / n };
            let r = self.tool(every, first, o.seed + u64::from(k), horizon, |from, to| {
                ends.push((from, -1.0));
                ends.push((to, 1.0));
            });
            out.up += r.up;
            out.down += r.down;
            out.failures += r.failures;
        }
        ends.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
        let work = g.load * n;
        out.wait = Some(if g.load >= out.availability() {
            f64::INFINITY
        } else if g.load == 0.0 {
            0.0
        } else {
            // in step they still come one by one
            let c = 0.5 * g.variation.max(0.01);
            let v = c * work * g.job_h;
            let never_down = c * pow(g.load, (2.0 * (n + 1.0)).sqrt() - 1.0) * g.job_h / (n * (1.0 - g.load));
            never_down + (waiting(&ends, n, work, v, horizon) - v / (n - work)) / work
        });
        out
    }

    /// One tool for `horizon` hours with PMs every `every` hours from `first`
    /// on; `stop` gets each time it is down.
    fn tool(&self, every: f64, first: f64, seed: u64, horizon: f64, mut stop: impl FnMut(f64, f64)) -> Run {
        let o = self.options;
        let mut rng = PyRandom::new(seed);
        let mut draw = || -ln(1.0 - rng.random());
        // a stream of its own: the same failures whatever the repairs
        let mut by_repair = PyRandom::new(seed + REPAIR_SEED);
        let mut repair = |age: f64| self.repairs.as_ref().map_or(o.mttr_h, |r| r.draw(age, &mut by_repair));
        let mut out = Run::default();
        let (mut t, mut age, mut next) = (0.0, 0.0, first);
        let mut left = self.residual(0.0, draw());
        while t < horizon {
            if t + left < next {
                // failure, repair, as good as new
                t += left;
                out.up += left;
                out.failures += 1;
                let (from, hours) = (t, repair(age + left));
                t += hours;
                out.down += hours;
                stop(from, t);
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
            let from = t;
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
                let hours = repair(age + left);
                t += hours;
                out.down += hours;
                age = 0.0;
            } else {
                age *= 1.0 - self.restoration;
            }
            stop(from, t);
            left = self.residual(age, draw());
            next += every;
            skip_missed(&mut next, every, t);
        }
        out
    }
}

/// Mean work waiting, in tool hours, over `horizon` hours on `tools` tools that
/// `work` tools' worth arrives at, half its variance an hour `v` (above 0);
/// `ends`: a tool goes down (-1) or comes up (+1), in time order.
fn waiting(ends: &[(f64, f64)], tools: f64, work: f64, v: f64, horizon: f64) -> f64 {
    let (mut t, mut up, mut area) = (0.0, tools, 0.0);
    let mut w = v / (tools - work);
    for &(at, change) in ends.iter().chain(&[(horizon, 0.0)]) {
        let to = at.min(horizon);
        if to > t {
            let (end, more) = grow(w, work - up, v, to - t);
            area += more;
            w = end;
        }
        (t, up) = (to, up + change);
    }
    area / horizon
}

/// `w` after `long` hours of `dw/dt = a + v / w`, and its integral.
fn grow(w: f64, a: f64, v: f64, long: f64) -> (f64, f64) {
    if a.abs() < 1e-6 {
        let end = (w * w + 2.0 * v * long).sqrt();
        return (end, (end * end * end - w * w * w) / (3.0 * v));
    }
    // with level = -v / a (where it settles for a < 0), u = w - level and
    // y = ln(u(long) / u): u (e^y - 1) + level y = a long, by Newton's method
    let (level, change) = (-v / a, a * long);
    let u = w - level;
    let end = if u.abs() < 1e-9 * level.abs() || (a < 0.0 && -change > u.max(0.0) + 40.0 * level) {
        level
    } else {
        let most = w + change + (2.0 * v * long).sqrt();
        let mut y = if a > 0.0 { ln((most - level) / u) } else { 0.0 };
        for _ in 0..50 {
            let e = u * exp(y);
            let step = (e - u + level * y - change) / (e + level).max(1e-12);
            y -= step;
            if step.abs() < 1e-9 {
                break;
            }
        }
        level + u * exp(y)
    };
    (end, (0.5 * (end * end - w * w) - v * long) / a)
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
