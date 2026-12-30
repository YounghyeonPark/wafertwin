//! Searching PM intervals and the release-control limit together ([`tune_joint`]).

use std::collections::BTreeMap;
use std::path::Path;

use wafertwin_core::{EquipmentType, Scenario};

use super::{
    BoxError, JointWorth, Objective, Options, PmTrial, PmTuned, PmTuning, Run, Trial, Tuned, Tuning, release_trial,
    setup, shipped_mean, tune_release_with,
};
use crate::joint_worth::{RunCache, Search, limited, tunable_types};
use crate::pm::tune_pm_cached;

/// What [`tune_joint`] searches: the PM search and the limit search, each
/// as on its own, and how many rounds of both.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct JointTuning {
    /// The PM search (`max_loss` and `target_shipped` are set by the joint search).
    pub pm: PmTuning,
    /// The limit search (its `max_loss` is the joint one; `seeds` also run the baseline).
    pub release: Tuning,
    /// Most rounds of PM search then limit search (a round that changes
    /// neither ends the search).
    pub rounds: u32,
    /// Seeds after the most the search used on which the baseline, the
    /// spec's PMs at the limit found and the best are run again (0: none).
    pub confirm_seeds: u32,
    /// Seeds of the baseline the target comes from, at least the most a
    /// trial may get (`seeds`, `max_seeds`). Its seeds start at the options'
    /// seed, as the trials' do: a trial is compared with the baseline seed
    /// by seed, against `max_loss` of the baseline's mean over all of them.
    pub baseline_seeds: u32,
    /// Searches the PMs and the limit again for each of these worths of an
    /// hour in lots (as [`Objective::Worth`]): [`JointTuned::worths`]. The
    /// lots lost are priced, so `max_loss` and the target do not bound them.
    /// The runs already made are not repeated.
    pub worths: Vec<f64>,
    /// The hours of `worths` are lead time ([`Objective::WorthLead`]).
    pub worths_lead: bool,
}

impl Default for JointTuning {
    fn default() -> Self {
        Self {
            pm: PmTuning::default(),
            release: Tuning::default(),
            rounds: 2,
            confirm_seeds: 0,
            baseline_seeds: 0,
            worths: Vec::new(),
            worths_lead: false,
        }
    }
}

impl JointTuning {
    /// Returns the value after `f` changed it (the type is `#[non_exhaustive]`).
    #[must_use]
    pub fn with(mut self, f: impl FnOnce(&mut Self)) -> Self {
        f(&mut self);
        self
    }
}

/// A trial of [`tune_joint`], as it ends.
#[derive(Debug, Clone, Copy)]
#[non_exhaustive]
pub enum JointTrial<'a> {
    /// The spec's PMs without release control: the baseline the output target comes from.
    Baseline(&'a Trial),
    /// A PM trial of round `.0` (at the round's limit).
    Pm(u32, &'a PmTrial),
    /// A limit trial of round `.0` (with the round's PMs).
    Release(u32, &'a Trial),
    /// A PM trial for an hour worth `.0` lots.
    WorthPm(f64, &'a PmTrial),
    /// A limit trial for an hour worth `.0` lots.
    WorthRelease(f64, &'a Trial),
}

/// One round of [`tune_joint`].
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct JointRound {
    /// The limit the PM search ran at (`None`: no release control).
    pub limit_before: Option<f64>,
    /// The PM search at that limit (`None`: the named types have no PM
    /// plan by time or wafers left).
    pub pm: Option<PmTuned>,
    /// The limit search with the PMs found.
    pub release: Tuned,
}

/// What [`tune_joint`] found.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct JointTuned {
    /// The spec's PMs without release control.
    pub baseline: Trial,
    /// Lots a trial had to ship on average: `1 - max_loss` of the baseline's
    /// (with [`Objective::Shipped`] or [`Objective::ShippedFirst`], of the most a round's PMs ship without
    /// control, if that is more).
    pub target_shipped: f64,
    /// The rounds, in order.
    pub rounds: Vec<JointRound>,
    /// The tuned equipment types (id -> type, relative to the spec's).
    pub equipment: BTreeMap<String, EquipmentType>,
    /// The limit found (`None`: none ships enough, or no control is best).
    pub limit: Option<f64>,
    /// The last round's trial of that limit (or its run without control).
    pub best: Trial,
    /// With `confirm_seeds`: the three runs again on fresh seeds.
    pub confirmed: Option<JointConfirmed>,
    /// The PMs and the limit for each of [`JointTuning::worths`], the least worth first.
    pub worths: Vec<JointWorth>,
}

/// [`JointTuned::confirmed`]: trials on seeds the search did not use
/// (feasible: at least `1 - max_loss` of this baseline's mean).
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct JointConfirmed {
    /// The spec's PMs without release control.
    pub baseline: Trial,
    /// The spec's PMs at the limit found (the PMs' share of the gain).
    pub limit_alone: Trial,
    /// The PMs and the limit found.
    pub best: Trial,
}

/// Searches PM intervals ([`crate::tune_pm`]) and the release-control limit
/// ([`tune_release_with`]) in turn, against one target: every trial must
/// ship on average at least `1 - release.max_loss` of the lots the line
/// ships with the spec's PMs and no release control (the baseline), so the
/// loss is not spent twice. The comparison is paired: on each seed a trial
/// may ship `max_loss` of the baseline's mean fewer lots than the baseline
/// on that seed, on average over its seeds.
///
/// A round runs the PM search at the limit found so far (none at first),
/// starting from the PMs found so far, then the limit search with the
/// PMs it found; the round's limit is the tightest that ships enough. The
/// search ends after `rounds` or a round that changes neither.
///
/// With [`Objective::Shipped`] or [`Objective::ShippedFirst`] in `pm.objective` the PM search gains lots,
/// which the limit search would spend on a tighter limit again if it only
/// had to keep the baseline's: the target rises to `1 - max_loss` of what the
/// PMs found ship without control (run on the baseline's seeds) when they
/// ship more. The confirmation judges by the baseline all the same.
///
/// A later round's factors apply to the intervals found before, and a type whose
/// PMs were dropped stays without. The tool counts stay as planned with the
/// spec's types.
///
/// With `worths` it then looks for the PMs and the limit of the greatest
/// value (lots shipped more than the baseline plus W for each hour of mean
/// cycle time saved) for each W: from the best point tried so far, the PM
/// search by [`Objective::Worth`] and a search of the limit in turn, for
/// `rounds` at most. Each W gets the best of all points tried, by any of
/// the searches, run on every seed of the baseline.
pub fn tune_joint(
    spec: &Path,
    opts: &Options,
    tuning: &JointTuning,
    progress: &mut dyn FnMut(JointTrial<'_>),
) -> Result<JointTuned, BoxError> {
    let JointTuning { pm, release, rounds, confirm_seeds, baseline_seeds, worths, worths_lead: _ } = tuning;
    if *rounds == 0 {
        return Err("the joint search needs at least one round".into());
    }
    if release.seeds == 0 {
        return Err("tuning needs at least one seed".into());
    }
    if !(0.0..1.0).contains(&release.max_loss) {
        return Err(format!("max loss {} not in [0, 1)", release.max_loss).into());
    }
    for &w in worths {
        Objective::Worth(w).check()?;
    }
    let cache = RunCache::default();
    let mut base = opts.clone();
    base.conwip = None;
    base.bottleneck_h = None;
    // the baseline: the spec's PMs (and the options' equipment), no control
    let s = setup(spec, &base)?;
    let tool_group: BTreeMap<String, String> =
        s.line.placements.iter().map(|p| (p.tool_id.clone(), p.tool_group.clone())).collect();
    // the runs of `o` (its equipment and limit) on seeds `from` .. `from + n`
    let runs_with = |o: &Options, from: u64, n: u32| -> Result<Vec<Run>, BoxError> {
        let s = setup(spec, o)?;
        let scenarios: Vec<Scenario> = (0..u64::from(n))
            .map(|k| {
                let mut sc = s.scenario.clone();
                sc.seed = from + k;
                sc
            })
            .collect();
        cache.runs(&s, &scenarios, &s.fab.equipment, &tool_group)
    };
    let n = [*baseline_seeds, release.seeds, release.max_seeds, pm.seeds, pm.max_seeds].into_iter().max().unwrap_or(1);
    let baseline = release_trial(None, runs_with(&base, opts.seed, n)?, true);
    progress(JointTrial::Baseline(&baseline));
    let mut mean = shipped_mean(&baseline.runs);
    let mut target = (1.0 - release.max_loss) * mean;
    // each seed's run may lose max_loss of the baseline's mean on that seed
    let floor = |runs: &[Run], mean: f64| -> Vec<f64> {
        runs.iter().map(|r| r.shipped as f64 - release.max_loss * mean).collect()
    };
    let mut by_seed = floor(&baseline.runs, mean);
    let mut equipment: BTreeMap<String, EquipmentType> = BTreeMap::new();
    let mut limit: Option<f64> = None;
    let mut done: Vec<JointRound> = Vec::new();
    // every limit tried with its PMs
    let mut points = Vec::new();
    for round in 0..*rounds {
        let mut at = base.clone();
        at.equipment.extend(equipment.clone());
        limited(&mut at, release.control, limit);
        // a type whose PMs were dropped has none left to scale
        let types = tunable_types(tuning, &s.fab.equipment, &equipment);
        let pm_tuned = if pm.types.is_empty() || !types.is_empty() {
            let pm_tuning = pm.clone().with(|t| {
                t.types = types;
                t.max_loss = release.max_loss;
                t.target_shipped = Some(target);
                t.target_by_seed.clone_from(&by_seed);
            });
            Some(tune_pm_cached(spec, &at, &pm_tuning, Some(&s.fab.equipment), &cache, &mut |t| {
                progress(JointTrial::Pm(round, t))
            })?)
        } else {
            None
        };
        let pm_changed = pm_tuned.as_ref().is_some_and(|p| p.best.changed.is_some() || p.best.planned);
        if let Some(p) = &pm_tuned {
            equipment.extend(p.equipment.clone());
        }
        let mut with = base.clone();
        with.equipment.extend(equipment.clone());
        if pm.objective != Objective::CycleTime && pm_changed {
            // the lots the PMs gained are not the limit's to spend
            let runs = runs_with(&with, opts.seed, n)?;
            let gained = shipped_mean(&runs);
            if gained > mean {
                mean = gained;
                target = (1.0 - release.max_loss) * mean;
                by_seed = floor(&runs, mean);
            }
        }
        let release_tuning = release.clone().with(|t| {
            t.target_shipped = Some(target);
            t.target_by_seed.clone_from(&by_seed);
        });
        let tuned = tune_release_with(spec, &with, &release_tuning, &mut |t| progress(JointTrial::Release(round, t)))?;
        for t in &tuned.trials {
            points.push((equipment.clone(), t.limit, t.runs.clone()));
        }
        let before = limit;
        limit = tuned.tightest.as_ref().and_then(|t| t.limit);
        done.push(JointRound { limit_before: before, pm: pm_tuned, release: tuned });
        if round > 0 && !pm_changed && limit == before {
            break;
        }
    }
    let last = &done.last().expect("one round at least").release;
    let best = last.tightest.clone().unwrap_or_else(|| last.trials[0].clone());
    let mut from = opts.seed;
    let confirmed = if *confirm_seeds > 0 {
        let most = done
            .iter()
            .flat_map(|r| {
                let pm = r.pm.iter().flat_map(|p| p.trials.iter().map(|t| t.runs.len()));
                pm.chain(r.release.trials.iter().map(|t| t.runs.len()))
            })
            .max()
            .unwrap_or(0)
            .max(baseline.runs.len());
        from += most as u64;
        let at_limit = |o: &Options| {
            let mut o = o.clone();
            limited(&mut o, release.control, limit);
            o
        };
        let again = release_trial(None, runs_with(&base, from, *confirm_seeds)?, true);
        let need = (1.0 - release.max_loss) * shipped_mean(&again.runs);
        let trial = |o: &Options| -> Result<Trial, BoxError> {
            let runs = runs_with(o, from, *confirm_seeds)?;
            let ok = shipped_mean(&runs) >= need;
            Ok(release_trial(limit, runs, ok))
        };
        let limit_alone = trial(&at_limit(&base))?;
        let mut with = base.clone();
        with.equipment.extend(equipment.clone());
        let best = trial(&at_limit(&with))?;
        Some(JointConfirmed { baseline: again, limit_alone, best })
    } else {
        None
    };
    let worths = if worths.is_empty() {
        Vec::new()
    } else {
        let mut search = Search::new(spec, &base, tuning, &cache, &s.fab.equipment, &baseline.runs);
        for (equipment, limit, runs) in &points {
            search.add(equipment, *limit, runs);
        }
        search.worths(confirmed.as_ref().map(|c| (from, c.baseline.runs.as_slice())), progress)?
    };
    Ok(JointTuned { baseline, target_shipped: target, rounds: done, equipment, limit, best, confirmed, worths })
}
