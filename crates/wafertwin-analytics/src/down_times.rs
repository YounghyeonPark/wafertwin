//! Mean repair and PM durations per key ([`down_times`]), as
//! [`plan_pm`](crate::plan_pm) wants them.
//!
//! A repair lasts from a tool's failure to its repair. A PM lasts from the
//! tool entering state `PM` to its next state change; PMs back to back
//! (the next one starting as one ends) count one each, a maintenance after
//! a condition alarm (`predictive_maintenance`) is left out, and a PM still
//! running at the stream's end is not counted.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use wafertwin_core::SimEvent;
use wafertwin_numeric::py_round;

use crate::AnalyticsError;
use crate::FailureFit;
use crate::logs::{FailureLog, Mark, Step, ToolLog};

/// How long failures and PMs kept the tools of one key down.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct DownTimes {
    /// The tools' key (as in [`fit_failures`](crate::fit_failures)).
    pub key: String,
    /// Tools with events.
    pub tools: usize,
    /// Repairs seen (failure to repair).
    pub repairs: usize,
    /// Mean hours from a failure to its repair.
    pub mttr_h: Option<f64>,
    /// PMs ended (maintenances after condition alarms left out).
    pub pms: usize,
    /// Mean hours of a PM.
    pub pm_h: Option<f64>,
}

#[derive(Default)]
pub(crate) struct Sums {
    tools: usize,
    repairs: usize,
    repair_h: f64,
    pms: usize,
    pm_h: f64,
    /// Start and end of each PM, minutes; one running at the end ends there.
    pub spans: Vec<(f64, f64)>,
}

/// Mean repair and PM hours per key: `key_of` maps tool id -> key; when
/// `None` or empty, a tool's key is its id up to the last `-`. Keys in name
/// order.
pub fn down_times(
    events: &[SimEvent],
    key_of: Option<&BTreeMap<String, String>>,
) -> Result<Vec<DownTimes>, AnalyticsError> {
    down_times_in(&[FailureLog::of(events)], key_of)
}

/// [`down_times`] over the tools of several logs.
pub fn down_times_in(
    logs: &[FailureLog],
    key_of: Option<&BTreeMap<String, String>>,
) -> Result<Vec<DownTimes>, AnalyticsError> {
    down_times_of(logs, key_of, [])
}

/// [`down_times_in`] by the keys of `fits`, those of the tools set apart
/// ([`FitOptions::set_apart`](crate::FitOptions::set_apart)) included.
pub fn down_times_of<'a>(
    logs: &[FailureLog],
    key_of: Option<&BTreeMap<String, String>>,
    fits: impl IntoIterator<Item = &'a FailureFit>,
) -> Result<Vec<DownTimes>, AnalyticsError> {
    let own = |f: &'a FailureFit| f.apart.as_ref().map(|a| ((a.share.log, a.share.tool.as_str()), &f.key));
    let apart: BTreeMap<(usize, &str), &String> = fits.into_iter().filter_map(own).collect();
    let mut from = 0;
    let mut keys: BTreeMap<String, Sums> = BTreeMap::new();
    for log in logs {
        for tool in &log.tools {
            let s = of_tool(tool, log);
            let first = from + tool.steps(log)[0].0;
            let key = match apart.get(&(first, &*tool.id)) {
                Some(&key) => key.clone(),
                None => log.key(&tool.id, key_of)?,
            };
            let k = keys.entry(key).or_default();
            k.tools += 1;
            k.repairs += s.repairs;
            k.repair_h += s.repair_h;
            k.pms += s.pms;
            k.pm_h += s.pm_h;
        }
        from += log.parts();
    }
    let mean = |h: f64, n: usize| (n > 0).then(|| py_round(h / n as f64, 4));
    Ok(keys
        .into_iter()
        .map(|(key, s)| DownTimes {
            key,
            tools: s.tools,
            repairs: s.repairs,
            mttr_h: mean(s.repair_h, s.repairs),
            pms: s.pms,
            pm_h: mean(s.pm_h, s.pms),
        })
        .collect())
}

pub(crate) fn of_tool(tool: &ToolLog, log: &FailureLog) -> Sums {
    let mut sums = Sums::default();
    let (mut failed_at, mut pm_since) = (None, None);
    let (mut predictive_next, mut predictive) = (false, false);
    for (_, t, step) in tool.steps(log) {
        let mark = match step {
            Step::Seen(mark) => mark,
            Step::Cut => continue,
            Step::End => {
                sums.spans.extend(pm_since.filter(|_| !predictive).map(|t0| (t0, t)));
                continue;
            }
            Step::Repaired => {
                (failed_at, pm_since, predictive_next, predictive) = (None, None, false, false);
                continue;
            }
        };
        match mark {
            Mark::Failure => {
                failed_at.get_or_insert(t);
            }
            Mark::Repair => {
                if let Some(t0) = failed_at.take() {
                    sums.repairs += 1;
                    sums.repair_h += (t - t0) / 60.0;
                }
            }
            Mark::Predictive => predictive_next = true,
            Mark::Pm | Mark::Down | Mark::Other => {
                if let Some(t0) = pm_since.take()
                    && !std::mem::take(&mut predictive)
                {
                    sums.pms += 1;
                    sums.pm_h += (t - t0) / 60.0;
                    sums.spans.push((t0, t));
                }
                if mark == Mark::Pm {
                    pm_since = Some(t);
                    predictive = std::mem::take(&mut predictive_next);
                }
            }
        }
    }
    sums
}
