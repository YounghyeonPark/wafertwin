//! Mean repair and PM durations per key ([`down_times`]), as
//! [`plan_pm`](crate::plan_pm) wants them.
//!
//! A repair lasts from a tool's failure to its repair. A PM lasts from the
//! tool entering state `PM` to its next state change; PMs back to back
//! (the next one starting as one ends) count one each, a maintenance after
//! a condition alarm (`predictive_maintenance`) is left out, and a PM still
//! running at the stream's end is not counted.

use std::collections::{BTreeMap, HashMap};

use serde::{Deserialize, Serialize};
use wafertwin_core::{EventKind, Name, SimEvent};
use wafertwin_numeric::py_round;

use crate::AnalyticsError;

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
struct Tool {
    failed_at: Option<f64>,
    pm_since: Option<f64>,
    predictive_next: bool,
    predictive: bool,
}

#[derive(Default)]
struct Sums {
    tools: usize,
    repairs: usize,
    repair_h: f64,
    pms: usize,
    pm_h: f64,
}

/// Mean repair and PM hours per key: `key_of` maps tool id -> key; when
/// `None` or empty, a tool's key is its id up to the last `-`. Keys in name
/// order.
pub fn down_times(
    events: &[SimEvent],
    key_of: Option<&BTreeMap<String, String>>,
) -> Result<Vec<DownTimes>, AnalyticsError> {
    let map = key_of.filter(|m| !m.is_empty());
    let mut order: Vec<Name> = Vec::new();
    let mut tools: HashMap<Name, (Tool, Sums)> = HashMap::new();
    for e in events {
        let Some(id) = &e.tool_id else { continue };
        let (tool, sums) = tools.entry(id.clone()).or_insert_with(|| {
            order.push(id.clone());
            Default::default()
        });
        match e.kind {
            EventKind::Failure => {
                tool.failed_at.get_or_insert(e.t);
            }
            EventKind::Repair => {
                if let Some(t0) = tool.failed_at.take() {
                    sums.repairs += 1;
                    sums.repair_h += (e.t - t0) / 60.0;
                }
            }
            EventKind::PredictiveMaintenance => tool.predictive_next = true,
            EventKind::ToolState => {
                if let Some(t0) = tool.pm_since.take()
                    && !std::mem::take(&mut tool.predictive)
                {
                    sums.pms += 1;
                    sums.pm_h += (e.t - t0) / 60.0;
                }
                if e.state.as_deref() == Some("PM") {
                    tool.pm_since = Some(e.t);
                    tool.predictive = std::mem::take(&mut tool.predictive_next);
                }
            }
            _ => {}
        }
    }
    let mut keys: BTreeMap<String, Sums> = BTreeMap::new();
    for id in order {
        let (_, s) = tools.remove(&id).expect("listed");
        let tid: &str = &id;
        let key = match map {
            Some(m) => m.get(tid).cloned().ok_or_else(|| AnalyticsError::UnknownTool(tid.into()))?,
            None => tid.rsplit_once('-').map_or(tid, |(g, _)| g).to_string(),
        };
        let k = keys.entry(key).or_default();
        k.tools += 1;
        k.repairs += s.repairs;
        k.repair_h += s.repair_h;
        k.pms += s.pms;
        k.pm_h += s.pm_h;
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
