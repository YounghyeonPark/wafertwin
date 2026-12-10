//! wafertwin-analytics (M9): KPIs from a [`SimEvent`] stream (sim or live).
//!
//! Port of the Python reference `wafertwin.analytics`; `kpis.json` is identical
//! (checked by `tests/parity.rs`). Sums run in event order with Python's
//! `sum()`, so the rounded KPIs match in every digit.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::hash::Hash;

use serde::{Deserialize, Serialize};
use wafertwin_core::{EventKind, SimEvent};
use wafertwin_numeric::{py_round, py_sum};

/// KPIs of one tool group.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GroupKpi {
    /// Tool group id.
    pub tool_group: String,
    /// Tools seen in the events.
    pub tools: usize,
    /// Share of tool time in PROD (3 decimals).
    pub utilization: f64,
    /// 1 - share of tool time DOWN (3 decimals).
    pub availability: f64,
    /// Failures.
    pub failures: usize,
    /// Mean time to repair in hours (2 decimals).
    pub mean_repair_h: Option<f64>,
    /// Sensor alarms.
    pub alarms: usize,
    /// Mean wait from queue to track-in in minutes (1 decimal).
    pub mean_queue_min: f64,
}

/// Fab KPIs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Kpis {
    /// Time of the last event.
    pub horizon_min: f64,
    /// Lots released.
    pub lots_released: usize,
    /// Lots shipped.
    pub lots_shipped: usize,
    /// Released minus shipped.
    pub wip_end: i64,
    /// Mean release-to-ship time in hours (2 decimals).
    pub mean_cycle_time_h: Option<f64>,
    /// Lots shipped per day (2 decimals).
    pub throughput_lots_per_day: f64,
    /// Per tool group, sorted by id.
    pub groups: Vec<GroupKpi>,
    /// Group with the highest utilization (the first one on a tie).
    pub bottleneck: Option<String>,
}

/// Errors of [`compute`].
#[derive(Debug, thiserror::Error)]
pub enum AnalyticsError {
    /// A tool is missing from the tool-to-group map.
    #[error("tool {0:?} has no tool group")]
    UnknownTool(String),
}

/// A map that remembers the order keys were first inserted (a Python dict).
struct Ordered<K, V> {
    index: HashMap<K, usize>,
    items: Vec<(K, V)>,
}

impl<K: Hash + Eq + Copy, V> Ordered<K, V> {
    fn new() -> Self {
        Self { index: HashMap::new(), items: Vec::new() }
    }

    fn insert(&mut self, k: K, v: V) {
        match self.index.get(&k) {
            Some(&i) => self.items[i].1 = v,
            None => {
                self.index.insert(k, self.items.len());
                self.items.push((k, v));
            }
        }
    }

    fn get(&self, k: &K) -> Option<&V> {
        self.index.get(k).map(|&i| &self.items[i].1)
    }
}

/// KPIs of an event stream. `tool_group_of` maps tool id -> group; when it is
/// `None` or empty, a tool's group is its id up to the last `-`.
pub fn compute(events: &[SimEvent], tool_group_of: Option<&BTreeMap<String, String>>) -> Result<Kpis, AnalyticsError> {
    let horizon = events.iter().map(|e| e.t).reduce(f64::max).unwrap_or(0.0);
    let map = tool_group_of.filter(|m| !m.is_empty());
    let group = |tool: Option<&str>| -> Result<String, AnalyticsError> {
        let tid = tool.unwrap_or("");
        match map {
            Some(m) => m.get(tid).cloned().ok_or_else(|| AnalyticsError::UnknownTool(tid.into())),
            None => Ok(tid.rsplit_once('-').map_or(tid, |(g, _)| g).to_string()),
        }
    };

    type Lot<'a> = Option<&'a str>;
    let mut release: HashMap<Lot<'_>, f64> = HashMap::new();
    let mut ship: Ordered<Lot<'_>, f64> = Ordered::new();
    let mut in_state: HashMap<String, HashMap<Option<&str>, f64>> = HashMap::new(); // group -> state -> min
    let mut current: Ordered<&str, (Option<&str>, f64)> = Ordered::new(); // tool -> (state, since)
    let mut tools_in: BTreeMap<String, HashSet<&str>> = BTreeMap::new();
    let mut queued: HashMap<(Lot<'_>, Option<&str>), f64> = HashMap::new();
    let mut waits: HashMap<String, Vec<f64>> = HashMap::new();
    let mut failed_at: HashMap<&str, f64> = HashMap::new();
    let mut repairs: HashMap<String, Vec<f64>> = HashMap::new();
    let mut failures: HashMap<String, usize> = HashMap::new();
    let mut alarms: HashMap<String, usize> = HashMap::new();

    for e in events {
        let tool = e.tool_id.as_deref();
        match e.kind {
            EventKind::LotRelease => {
                release.insert(e.lot_id.as_deref(), e.t);
            }
            EventKind::LotShip => ship.insert(e.lot_id.as_deref(), e.t),
            EventKind::ToolState => {
                let g = group(tool)?;
                let tid = tool.unwrap_or("");
                tools_in.entry(g.clone()).or_default().insert(tid);
                if let Some(&(state, since)) = current.get(&tid) {
                    *in_state.entry(g).or_default().entry(state).or_insert(0.0) += e.t - since;
                }
                current.insert(tid, (e.state.as_deref(), e.t));
            }
            EventKind::Queue => {
                queued.insert((e.lot_id.as_deref(), e.step_id.as_deref()), e.t);
            }
            EventKind::TrackIn => {
                if let Some(t0) = queued.remove(&(e.lot_id.as_deref(), e.step_id.as_deref())) {
                    waits.entry(group(tool)?).or_default().push(e.t - t0);
                }
            }
            EventKind::Failure => {
                *failures.entry(group(tool)?).or_default() += 1;
                failed_at.insert(tool.unwrap_or(""), e.t);
            }
            EventKind::Repair => {
                if let Some(t0) = failed_at.remove(tool.unwrap_or("")) {
                    repairs.entry(group(tool)?).or_default().push(e.t - t0);
                }
            }
            EventKind::Alarm => *alarms.entry(group(tool)?).or_default() += 1,
            _ => {}
        }
    }
    for &(tid, (state, since)) in &current.items {
        // close the last interval of every tool
        *in_state.entry(group(Some(tid))?).or_default().entry(state).or_insert(0.0) += horizon - since;
    }

    let share = |g: &str, state: &str, n: usize| -> f64 {
        if horizon == 0.0 {
            return 0.0;
        }
        let t = in_state.get(g).and_then(|m| m.get(&Some(state))).copied().unwrap_or(0.0);
        py_round(t / (n as f64 * horizon), 3)
    };
    let mean = |xs: &[f64]| py_sum(xs.iter().copied()) / xs.len() as f64;

    let cts: Vec<f64> = ship.items.iter().filter_map(|(lot, t)| release.get(lot).map(|r| t - r)).collect::<Vec<_>>();
    let groups: Vec<GroupKpi> = tools_in
        .iter()
        .map(|(g, tools)| {
            let n = tools.len();
            GroupKpi {
                tool_group: g.clone(),
                tools: n,
                utilization: share(g, "PROD", n),
                availability: py_round(1.0 - share(g, "DOWN", n), 3),
                failures: failures.get(g).copied().unwrap_or(0),
                mean_repair_h: repairs.get(g).filter(|r| !r.is_empty()).map(|r| py_round(mean(r) / 60.0, 2)),
                alarms: alarms.get(g).copied().unwrap_or(0),
                mean_queue_min: waits.get(g).filter(|w| !w.is_empty()).map_or(0.0, |w| py_round(mean(w), 1)),
            }
        })
        .collect();
    let days = if horizon != 0.0 { horizon / 1440.0 } else { 0.0 };
    // Python's max() keeps the first of equal maxima.
    let bottleneck = groups.iter().fold(None::<&GroupKpi>, |best, k| match best {
        Some(b) if b.utilization >= k.utilization => Some(b),
        _ => Some(k),
    });
    Ok(Kpis {
        horizon_min: horizon,
        lots_released: release.len(),
        lots_shipped: ship.items.len(),
        wip_end: release.len() as i64 - ship.items.len() as i64,
        mean_cycle_time_h: (!cts.is_empty()).then(|| py_round(mean(&cts) / 60.0, 2)),
        throughput_lots_per_day: if days != 0.0 { py_round(ship.items.len() as f64 / days, 2) } else { 0.0 },
        bottleneck: bottleneck.map(|b| b.tool_group.clone()),
        groups,
    })
}

/// `kpis.json` as the Python reference writes it (`model_dump_json(indent=2)`).
pub fn to_json(kpis: &Kpis) -> String {
    serde_json::to_string_pretty(kpis).expect("KPIs serialize")
}
