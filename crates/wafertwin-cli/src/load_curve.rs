//! Lines compared at the same release plans ([`load_curve`],
//! `wafertwin load-curve`): what each ships, its cycle time and its WIP at
//! every factor on the wafer starts, paired by seed with the line as given.

use std::path::Path;

use wafertwin_analytics::PmOverlap;

use super::cases::{EquipmentCase, Verdict, check_cases, with_case};
use super::downtime::{Lever, mean_ci, with_base};
use super::keep_up::{RateRun, RateTrial, rate_jobs};
use super::{BoxError, Options, Setup, clear_of, setup, setup_pm_overlaps};

/// What [`load_curve`] runs.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct LoadCurve {
    /// Factors on every product's wafer starts, in the order reported.
    pub factors: Vec<f64>,
    /// Lines to compare with the one as given: a name and the levers pulled
    /// (on top of `base`).
    pub lines: Vec<(String, Vec<(String, Lever)>)>,
    /// Seeds per line and factor (`Options::seed` and the next ones).
    pub seeds: u32,
    /// Start of the window, hours (`None`: half the horizon).
    pub from_h: Option<f64>,
    /// As `KeepUp::slack`, for `RateTrial::keeps_up`.
    pub slack: f64,
    /// Levers pulled on every line first, the one as given too.
    pub base: Vec<(String, Lever)>,
    /// Other equipment to repeat every line and factor with, over
    /// `Options::equipment`: [`LoadCurves::verdict`] says whether the
    /// comparison comes out alike. Needs two seeds.
    pub cases: Vec<EquipmentCase>,
}

impl Default for LoadCurve {
    fn default() -> Self {
        Self {
            factors: vec![0.85, 0.9, 0.95, 1.0],
            lines: Vec::new(),
            seeds: 3,
            from_h: None,
            slack: 0.005,
            base: Vec::new(),
            cases: Vec::new(),
        }
    }
}

impl LoadCurve {
    /// Returns the value after `f` changed it (the type is `#[non_exhaustive]`).
    #[must_use]
    pub fn with(mut self, f: impl FnOnce(&mut Self)) -> Self {
        f(&mut self);
        self
    }
}

/// A mean difference and the half-width of its 95 % interval (`None` with
/// one seed).
pub type Paired = (f64, Option<f64>);

/// One line at one factor.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct LoadPoint {
    /// Its runs over the window.
    pub trial: RateTrial,
    /// Lots shipped in the window more than the line as given at the same
    /// factor, paired by seed (`None` for the line as given).
    pub added_shipped: Option<Paired>,
    /// Cycle time of the window's lots less than the line as given, hours.
    pub saved_cycle_time_h: Option<Paired>,
    /// Lots in the line at the end less than in the line as given.
    pub saved_wip: Option<Paired>,
    /// Lots scrapped in the window more than in the line as given.
    pub added_scrapped: Option<Paired>,
    /// Tool failures in the window more than in the line as given.
    pub added_failures: Option<Paired>,
    /// Tool-hours in PMs in the window less than in the line as given.
    pub saved_pm_h: Option<Paired>,
    /// Tool-hours under repair in the window less than in the line as given.
    pub saved_down_h: Option<Paired>,
}

/// One line over the factors.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct LoadLine {
    /// Its name (the first line: [`AS_GIVEN`]).
    pub name: String,
    /// The case it ran in (`None`: the equipment as given).
    pub case: Option<String>,
    /// One point per factor.
    pub points: Vec<LoadPoint>,
}

/// The name of the first line of a [`LoadCurves`].
pub const AS_GIVEN: &str = "as given";

/// What [`load_curve`] found.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct LoadCurves {
    /// The window's start, hours.
    pub from_h: f64,
    /// The line as given, then the others in their order.
    pub lines: Vec<LoadLine>,
    /// The same lines in each of `LoadCurve::cases`, one case after the
    /// other, each compared with the line as given in that case.
    pub cases: Vec<LoadLine>,
}

impl LoadCurves {
    /// Whether line `line` (index in `lines`) is better than the line as
    /// given at factor `point` with the equipment as given and in every case,
    /// by `gain` (such as `|p| p.added_shipped`; above 0 is better). `None`
    /// without cases, for the line as given, or with an index out of range.
    #[must_use]
    pub fn verdict(&self, line: usize, point: usize, gain: impl Fn(&LoadPoint) -> Option<Paired>) -> Option<Verdict> {
        let name = &self.lines.get(line).filter(|_| line > 0 && !self.cases.is_empty())?.name;
        self.lines[line].points.get(point)?;
        Some(Verdict::of(self.lines.iter().chain(&self.cases).filter(|l| l.name == *name).map(|l| {
            let (mean, hw) = gain(&l.points[point])?;
            clear_of(mean, hw, 0.0).then_some(mean > 0.0)
        })))
    }
}

/// A line's name, its case and its setup.
type Line = (String, Option<String>, Setup);

/// The line as given and the others, then the same in each case. All are set up
/// before the first simulation, so a bad lever shows at once.
fn setups(spec: &Path, opts: &Options, curve: &LoadCurve) -> Result<Vec<Line>, BoxError> {
    let mut names = vec![AS_GIVEN];
    for (name, levers) in &curve.lines {
        if name.is_empty() || names.contains(&name.as_str()) {
            return Err(format!("load-curve: line name {name:?} is empty or taken").into());
        }
        if levers.is_empty() {
            return Err(format!("load-curve: line {name:?} pulls no lever").into());
        }
        names.push(name);
    }
    let mut setups = Vec::with_capacity(names.len() * (1 + curve.cases.len()));
    for case in std::iter::once(None).chain(curve.cases.iter().map(Some)) {
        for (name, levers) in names.iter().zip(std::iter::once(&[][..]).chain(curve.lines.iter().map(|(_, l)| &l[..])))
        {
            let mut s = setup(spec, opts)?;
            if let Some(c) = case {
                s.fab.equipment = with_case(&s.fab.equipment, c)?;
            }
            with_base(&mut s, &curve.base)?;
            with_base(&mut s, levers)?;
            setups.push(((*name).to_string(), case.map(|c| c.0.clone()), s));
        }
    }
    Ok(setups)
}

/// The groups of one line of a [`LoadCurve`] whose tools do their PMs at the same
/// time, from [`curve_pm_overlaps`].
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct LineOverlaps {
    /// The line's name (the first: [`AS_GIVEN`]).
    pub name: String,
    /// The case it ran in (`None`: the equipment as given).
    pub case: Option<String>,
    /// As [`line_pm_overlaps`](super::line_pm_overlaps) gives them.
    pub overlaps: Vec<PmOverlap>,
    /// Groups among `overlaps` that are not in the line it is compared with (the
    /// line as given in the same case; for that one, the line as given without a
    /// case). Only groups whose tools or equipment differ between the two: others
    /// near the limit come and go by chance.
    pub only_here: Vec<String>,
    /// The other way round: groups the line it is compared with has.
    pub only_there: Vec<String>,
}

/// The groups whose tools do their PMs at the same time in every line of `curve`
/// and every case, from one simulation each at `opts.seed` and the release plan of
/// `opts` (none where no tool has a PM). A difference between two lines may be one
/// of how their PMs fall, gone once those are spread ([`Options::pm_stagger`]).
///
/// # Errors
///
/// As [`load_curve`] for the lines, or a failed simulation.
pub fn curve_pm_overlaps(spec: &Path, opts: &Options, curve: &LoadCurve) -> Result<Vec<LineOverlaps>, BoxError> {
    let lines = setups(spec, opts, curve)?;
    let mut found = Vec::with_capacity(lines.len());
    for chunk in lines.chunks(super::threads()) {
        let done: Vec<Result<Vec<PmOverlap>, BoxError>> = std::thread::scope(|scope| {
            let handles: Vec<_> = chunk.iter().map(|(_, _, s)| scope.spawn(|| setup_pm_overlaps(s))).collect();
            handles.into_iter().map(|h| h.join().expect("simulation thread panicked")).collect()
        });
        for f in done {
            found.push(f?);
        }
    }
    let n_lines = 1 + curve.lines.len();
    let has = |k: usize, group: &str| found[k].iter().any(|o| o.key == group);
    let differs = |a: &Setup, b: &Setup, group: &str| {
        let of = |s: &Setup| {
            let g = s.groups.iter().find(|g| g.id == group)?;
            Some((g.count, s.fab.equipment.get(&g.equipment_type).cloned()))
        };
        of(a) != of(b)
    };
    let only = |k: usize, other: usize| -> Vec<String> {
        let keys = found[k].iter().map(|o| &o.key);
        keys.filter(|g| !has(other, g) && differs(&lines[k].2, &lines[other].2, g)).cloned().collect()
    };
    Ok(lines
        .iter()
        .enumerate()
        .map(|(k, (name, case, _))| {
            let other = if k % n_lines == 0 { 0 } else { k - k % n_lines };
            LineOverlaps {
                name: name.clone(),
                case: case.clone(),
                overlaps: found[k].clone(),
                only_here: only(k, other),
                only_there: only(other, k),
            }
        })
        .collect())
}

/// Runs the line as given and each of `curve.lines` at every factor on the
/// same seeds (capacity plan and layout as the spec gives them, simulation
/// only), then again in each of `curve.cases`. `progress` sees each line as
/// it ends.
///
/// # Errors
///
/// A bad factor, name or window, no seed, a lever that changes nothing, or
/// a failed simulation.
pub fn load_curve(
    spec: &Path,
    opts: &Options,
    curve: &LoadCurve,
    progress: &mut dyn FnMut(&LoadLine),
) -> Result<LoadCurves, BoxError> {
    if curve.seeds == 0 {
        return Err("load-curve needs at least one seed".into());
    }
    if curve.factors.is_empty() || !curve.factors.iter().all(|f| f.is_finite() && *f > 0.0) {
        return Err("load-curve needs positive factors".into());
    }
    if !(0.0..1.0).contains(&curve.slack) {
        return Err("load-curve: slack must be in [0, 1)".into());
    }
    check_cases(&curve.cases, curve.seeds)?;
    let setups = setups(spec, opts, curve)?;
    let n_lines = 1 + curve.lines.len();
    let horizon_h = setups[0].2.scenario.horizon_h;
    let from_h = curve.from_h.unwrap_or(0.5 * horizon_h);
    if !(from_h >= 0.0 && from_h < horizon_h) {
        return Err(format!("load-curve: the window must start before the horizon ({horizon_h} h)").into());
    }
    let jobs: Vec<(f64, u64)> =
        curve.factors.iter().flat_map(|&f| (0..u64::from(curve.seeds)).map(move |k| (f, opts.seed + k))).collect();
    let mut lines: Vec<LoadLine> = Vec::with_capacity(setups.len());
    for (k, (name, case, s)) in setups.iter().enumerate() {
        // the line as given in the same case
        let first = k - k % n_lines;
        let runs = rate_jobs(s, &jobs, from_h)?;
        let points = curve
            .factors
            .iter()
            .zip(runs.chunks(curve.seeds as usize))
            .enumerate()
            .map(|(i, (&f, runs))| {
                let given = lines.get(first).map(|g| &g.points[i].trial.runs[..]);
                let diff = |figure: &dyn Fn(&RateRun, &RateRun) -> Option<f64>| {
                    let ds: Vec<f64> = given?.iter().zip(runs).filter_map(|(g, r)| figure(g, r)).collect();
                    let (mean, hw) = mean_ci(&ds);
                    Some((mean?, hw))
                };
                LoadPoint {
                    added_shipped: diff(&|g, r| Some(r.shipped as f64 - g.shipped as f64)),
                    saved_cycle_time_h: diff(&|g, r| Some(g.cycle_time_h? - r.cycle_time_h?)),
                    saved_wip: diff(&|g, r| Some((g.wip_end - r.wip_end) as f64)),
                    added_scrapped: diff(&|g, r| Some(r.scrapped as f64 - g.scrapped as f64)),
                    added_failures: diff(&|g, r| Some(r.failures as f64 - g.failures as f64)),
                    saved_pm_h: diff(&|g, r| Some(g.pm_h - r.pm_h)),
                    saved_down_h: diff(&|g, r| Some(g.down_h - r.down_h)),
                    trial: RateTrial::of(f, runs.to_vec(), curve.slack),
                }
            })
            .collect();
        let line = LoadLine { name: name.clone(), case: case.clone(), points };
        progress(&line);
        lines.push(line);
    }
    let cases = lines.split_off(n_lines);
    Ok(LoadCurves { from_h, lines, cases })
}
