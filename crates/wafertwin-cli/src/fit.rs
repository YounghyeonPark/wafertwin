//! Failure models and PM plans from an event file ([`fit_events`],
//! `wafertwin fit`): what a fab's own log says about its tools' wear-out.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::Serialize;
use wafertwin_analytics::{
    Bound, Criterion, DownTimes, FailureFit, FailureLog, FitOptions, FrequentFailer, ModelChoice, PmAdvice, PmClock,
    PmGroup, PmOverlap, PmPlan, PmPlanOptions, SelectOptions, SilentTool, apply_fits_at, combined_start_p,
    down_times_of, fit_failures_in, frequent_failers, plan_pm, select_failure_models_in, silent_tools,
};
use wafertwin_core::{EquipmentType, SimEvent, ToolModel};

use super::BoxError;
use super::pm::scale_pm;

/// How the PMs of a group planned for as a whole fall ([`FitRun::plan_group`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum GroupPms {
    /// As in the events: together where [`PmOverlap::is_clustered`] says so.
    Seen,
    /// All tools at the same time.
    Together,
    /// Spread over the interval (`Scenario.pm_stagger`).
    Staggered,
}

/// How [`fit_events`] fits and plans.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct FitRun {
    /// The fit (PM clock, a known restoration, known ones and major repair
    /// hours per key; with `select` only those per key count).
    pub fit: FitOptions,
    /// Choose the PM clock and restoration per key by AIC or BIC (`criterion`)
    /// ([`select_failure_models_in`]) instead of `fit`'s.
    pub select: bool,
    /// The criterion `select` chooses by (default AIC).
    pub criterion: Criterion,
    /// Fit and plan the tools that fail more often than the others of their key
    /// apart from them, at the level `alpha` ([`FitOptions::set_apart`], which
    /// this sets).
    pub set_apart: bool,
    /// Plan PM intervals (default true).
    pub plan: bool,
    /// Plan for the shortest wait of the work of a key's tools together
    /// ([`PmGroup`], with their number, load, job hours and
    /// how evenly the jobs come in the events)
    /// instead of one tool's availability. A tool set apart is planned alone.
    pub plan_group: Option<GroupPms>,
    /// Hours a failure keeps a tool down, for every key (`None`: each key's
    /// mean from the events).
    pub mttr_h: Option<f64>,
    /// Hours a PM keeps a tool down, for every key (`None`: each key's mean
    /// from the events; keys without PMs then get no plan).
    pub pm_h: Option<f64>,
    /// Restoration of the planned PM, for every key (`None`: a key's known
    /// one in `fit.restorations`, else the fit's, else 1).
    pub plan_restoration: Option<f64>,
    /// Restorations of the planned PM per key, over `plan_restoration` (a
    /// PM procedure planned to restore more or less than the one seen).
    pub plan_restorations: BTreeMap<String, f64>,
    /// PMs are planned only when the fit's `ageing_p` is below this.
    pub alpha: f64,
    /// Failure-scale lengths run per interval.
    pub cycles: u32,
    /// Seed of the plans' random numbers.
    pub seed: u64,
}

impl Default for FitRun {
    fn default() -> Self {
        let p = PmPlanOptions::new(0.0, 0.0);
        Self {
            fit: FitOptions::default(),
            select: false,
            criterion: Criterion::Aic,
            set_apart: false,
            plan: true,
            plan_group: None,
            mttr_h: None,
            pm_h: None,
            plan_restoration: None,
            plan_restorations: BTreeMap::new(),
            alpha: p.alpha,
            cycles: p.cycles,
            seed: p.seed,
        }
    }
}

impl FitRun {
    /// Returns the value after `f` changed it (the type is `#[non_exhaustive]`).
    #[must_use]
    pub fn with(mut self, f: impl FnOnce(&mut Self)) -> Self {
        f(&mut self);
        self
    }
}

/// One key's fit, down times and plan.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[non_exhaustive]
pub struct KeyFit {
    /// The failure model.
    pub fit: FailureFit,
    /// The failure clock during PMs it was fitted (and planned) with.
    pub pm_clock: PmClock,
    /// The candidate chosen (with `FitRun.select`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chosen: Option<ModelChoice>,
    /// The candidates compared (with `FitRun.select`).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub candidates: Vec<ModelChoice>,
    /// The mean repair and PM hours seen.
    pub down: DownTimes,
    /// The PM plan (with `FitRun.plan` and known repair and PM hours).
    pub plan: Option<PmPlan>,
}

/// What [`fit_events`] found, per key in name order.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[non_exhaustive]
pub struct Fitted {
    /// Logs read (those that carry another on count too).
    pub logs: usize,
    /// Events read, in all logs.
    pub events: usize,
    /// Hours from the first to the last event, summed over the logs.
    pub span_h: f64,
    /// p-value of "the tools were new where the logs begin", all keys together
    /// ([`combined_start_p`]); `None` when no tool was taken as new.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start_p: Option<f64>,
    /// Tools that may have been taken out of service ([`silent_tools`]).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub silent: Vec<SilentTool>,
    /// Tools that fail more often than the others of their key ([`frequent_failers`]);
    /// with `FitRun.set_apart` those set apart.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub often: Vec<FrequentFailer>,
    /// Keys whose tools do their PMs at the same time ([`PmOverlap::is_clustered`]),
    /// the most tool time lost together first.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub pm_overlaps: Vec<PmOverlap>,
    /// The keys.
    pub keys: Vec<KeyFit>,
}

/// Fits failure models per key (`key_of`: tool id -> key, else the id up
/// to its last `-`) and plans their PMs from the mean repair and PM hours
/// seen, or those of `run`.
pub fn fit_events(
    events: &[SimEvent],
    key_of: Option<&BTreeMap<String, String>>,
    run: &FitRun,
) -> Result<Fitted, BoxError> {
    fit_logs(&[FailureLog::of(events)], key_of, run)
}

/// [`fit_events`] on several logs together ([`read_failure_log`]): several
/// years, or several fabs with the same equipment types. Each key gets one
/// model and one plan; `FailureFit::agreement` says whether its logs agree. A
/// year that carries another on is joined to it by [`FailureLog::then`].
pub fn fit_logs(
    logs: &[FailureLog],
    key_of: Option<&BTreeMap<String, String>>,
    run: &FitRun,
) -> Result<Fitted, BoxError> {
    type Fit = (FailureFit, Option<ModelChoice>, Vec<ModelChoice>);
    let set_apart = run.set_apart.then_some(run.alpha);
    let fits: Vec<Fit> = if run.select {
        let o = SelectOptions::default().with(|o| {
            o.criterion = run.criterion;
            o.restorations = run.fit.restorations.clone();
            o.major_mttr_h = run.fit.major_mttr_h.clone();
            o.set_apart = set_apart;
        });
        select_failure_models_in(logs, key_of, &o)?.into_iter().map(|s| (s.fit, Some(s.chosen), s.candidates)).collect()
    } else {
        fit_failures_in(logs, key_of, &run.fit.clone().with(|o| o.set_apart = set_apart))?
            .into_iter()
            .map(|f| (f, None, Vec::new()))
            .collect()
    };
    if let Some(k) = run.plan_restorations.keys().find(|k| !fits.iter().any(|f| &f.0.key == *k)) {
        return Err(format!("plan restoration of {k:?}: no such key in the events").into());
    }
    let often = if run.set_apart {
        let mut apart: Vec<FrequentFailer> = fits.iter().filter_map(|f| f.0.apart.clone()).collect();
        apart.sort_by(|a, b| a.share.p.total_cmp(&b.share.p));
        apart
    } else {
        frequent_failers(fits.iter().map(|f| &f.0), run.alpha)
    };
    let start_p = combined_start_p(fits.iter().map(|f| &f.0));
    let mut down: BTreeMap<String, DownTimes> =
        down_times_of(logs, key_of, fits.iter().map(|f| &f.0))?.into_iter().map(|d| (d.key.clone(), d)).collect();
    let pairs: Vec<(Fit, DownTimes)> = fits
        .into_iter()
        .map(|f| {
            let down = down.remove(&f.0.key).expect("same keys");
            (f, down)
        })
        .collect();
    let pm_overlaps = crate::clustered(logs, key_of)?;
    // tools of a key in a log, those set apart too
    let mut tools: BTreeMap<&str, usize> = BTreeMap::new();
    for ((fit, ..), down) in &pairs {
        *tools.entry(fit.base_key()).or_default() += down.tools;
    }
    let group = |fit: &FailureFit, down: &DownTimes| {
        let pms = run.plan_group.filter(|_| fit.apart.is_none())?;
        let n = (tools[fit.base_key()] as f64 / down.logs.max(1) as f64).round() as u32;
        let mut g = PmGroup::new(n.max(1), down.load?, down.job_h?);
        g.variation = down.variation.unwrap_or(1.0);
        g.together = match pms {
            GroupPms::Seen => pm_overlaps.iter().any(|o| o.key == fit.base_key()),
            GroupPms::Together => true,
            GroupPms::Staggered => false,
        };
        Some(g)
    };
    let threads = crate::threads().min(pairs.len()).max(1);
    let one = |((fit, chosen, candidates), down): &(Fit, DownTimes)| {
        let clock = chosen.as_ref().map_or(run.fit.pm_clock, |c| c.pm_clock);
        let plan = match (run.plan, run.mttr_h.or(down.mttr_h), run.pm_h.or(down.pm_h)) {
            (true, Some(mttr), Some(pm)) => Some(plan_pm(
                fit,
                &PmPlanOptions::new(mttr, pm).with(|o| {
                    o.restoration = run
                        .plan_restorations
                        .get(fit.base_key())
                        .copied()
                        .or(run.plan_restoration)
                        .or_else(|| run.fit.restorations.get(fit.base_key()).copied().filter(|r| !r.is_nan()));
                    o.pm_clock = clock;
                    o.alpha = run.alpha;
                    o.cycles = run.cycles;
                    o.seed = run.seed;
                    o.group = group(fit, down);
                }),
            )),
            _ => None,
        };
        KeyFit {
            fit: fit.clone(),
            pm_clock: clock,
            chosen: chosen.clone(),
            candidates: candidates.clone(),
            down: down.clone(),
            plan,
        }
    };
    let keys: Vec<KeyFit> = std::thread::scope(|s| {
        let one = &one;
        let handles: Vec<_> = pairs
            .chunks(pairs.len().div_ceil(threads).max(1))
            .map(|c| s.spawn(move || c.iter().map(one).collect::<Vec<_>>()))
            .collect();
        handles.into_iter().flat_map(|h| h.join().expect("worker panicked")).collect()
    });
    Ok(Fitted {
        logs: logs.iter().map(FailureLog::parts).sum(),
        events: logs.iter().map(FailureLog::events).sum(),
        span_h: logs.iter().map(FailureLog::span_h).sum(),
        start_p,
        silent: silent_tools(logs, run.alpha),
        often,
        pm_overlaps,
        keys,
    })
}

/// The equipment types of the fab spec `spec` that `fitted` has a key for
/// (keys are equipment type ids), failing and repaired as fitted
/// ([`apply_fits_at`] with the ageing test's level `alpha`; `bound`:
/// the fit, or an end of the 95 % interval of what major failures cost): what
/// [`crate::Options::equipment`] and a case of [`crate::LoadCurve`] or
/// [`crate::BreakEvenOptions`] take. Tools set apart (`FitRun.set_apart`) get
/// models of their own in the type (`EquipmentType::tools`), unless there are
/// several logs: the spec is of one line, and a tool belongs to its log. An
/// error when no key is a type.
pub fn fitted_equipment(
    spec: &Path,
    fitted: &Fitted,
    alpha: f64,
    bound: Bound,
) -> Result<BTreeMap<String, EquipmentType>, BoxError> {
    let types = wafertwin_ingest::load(spec, None, &crate::registry())?.equipment;
    let out: BTreeMap<String, EquipmentType> = fitted
        .keys
        .iter()
        .filter_map(|k| {
            let apart = fitted.keys.iter().map(|o| &o.fit).filter(|f| own_tool(f) && f.base_key() == k.fit.key);
            let eq = apply_fits_at(types.get(&k.fit.key)?, &k.fit, apart, alpha, bound);
            Some((k.fit.key.clone(), eq))
        })
        .collect();
    if out.is_empty() {
        return Err("no key of the events is an equipment type of the spec (map tool ids to type ids)".into());
    }
    Ok(out)
}

/// Whether `f` is the fit of a tool set apart in a single log.
fn own_tool(f: &FailureFit) -> bool {
    f.apart.as_ref().is_some_and(|a| f.key == format!("{}/{}", a.key, a.share.tool))
}

/// `equipment` (of [`fitted_equipment`]) with the PMs `fitted` planned: each
/// type's plans by time, and those of its tools set apart, with their
/// intervals scaled so that the most frequent one comes as often as planned,
/// or without them where no PM pays or the tools do not age. Types without a
/// plan or without PMs by time stay as they are.
pub fn planned_equipment(
    equipment: &BTreeMap<String, EquipmentType>,
    fitted: &Fitted,
) -> BTreeMap<String, EquipmentType> {
    let planned = |id: &str, eq: &EquipmentType, tool: &str| {
        let model = eq.of_tool(tool);
        let of = |f: &FailureFit| match &f.apart {
            Some(a) => a.share.tool == tool && a.key == id && own_tool(f),
            None => tool.is_empty() && f.key == id,
        };
        let plan = fitted.keys.iter().find(|k| of(&k.fit)).and_then(|k| k.plan.as_ref());
        let every = model.pm.iter().filter_map(|m| m.every_h).fold(f64::INFINITY, f64::min);
        let factor = match plan.map(|p| (p.advice, p.every_h)) {
            Some((PmAdvice::Pm, Some(h))) => h / every,
            Some((PmAdvice::NoGain | PmAdvice::NoAgeing, _)) => 0.0,
            _ => 1.0,
        };
        if every.is_finite() { scale_pm(&model, factor).unwrap_or(model) } else { model }
    };
    let one = |(id, eq): (&String, &EquipmentType)| {
        let mut out = planned(id, eq, "");
        let own = eq.tools.keys().map(|t| (t.clone(), ToolModel::between(&out, &planned(id, eq, t)))).collect();
        out.tools = own;
        (id.clone(), out)
    };
    equipment.iter().map(one).collect()
}

/// The events of `path`: a `.parquet` file, a JSONL file, or a run's
/// output folder (its `events.parquet`, else `events.jsonl`).
pub fn read_event_file(path: &Path) -> Result<Vec<SimEvent>, BoxError> {
    let file = event_file(path);
    if file.extension().is_some_and(|x| x == "parquet") {
        return Ok(wafertwin_parquet::read_events(&file)?);
    }
    let events = wafertwin_core::read_jsonl(&file)?.collect::<Result<Vec<_>, _>>()?;
    Ok(events)
}

/// What the failure fits read of the events of `path` (as
/// [`read_event_file`]), without holding them all in memory.
pub fn read_failure_log(path: &Path) -> Result<FailureLog, BoxError> {
    let file = event_file(path);
    let mut log = FailureLog::default();
    if file.extension().is_some_and(|x| x == "parquet") {
        wafertwin_parquet::for_each_event(&file, |e| {
            log.push(&e);
            Ok::<_, wafertwin_parquet::Error>(())
        })?;
    } else {
        for e in wafertwin_core::read_jsonl(&file)? {
            log.push(&e?);
        }
    }
    Ok(log)
}

fn event_file(path: &Path) -> PathBuf {
    if !path.is_dir() {
        return path.to_path_buf();
    }
    let parquet = path.join("events.parquet");
    if parquet.exists() { parquet } else { path.join("events.jsonl") }
}

/// `stops` or `runs`.
pub fn pm_clock_of(s: &str) -> Result<PmClock, String> {
    match s {
        "stops" => Ok(PmClock::Stops),
        "runs" => Ok(PmClock::Runs),
        other => Err(format!("{other:?} is not stops or runs")),
    }
}
