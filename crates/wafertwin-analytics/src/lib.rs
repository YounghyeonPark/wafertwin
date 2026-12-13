//! wafertwin-analytics (M9): KPIs from a [`SimEvent`] stream (sim or live).
//!
//! Port of the Python reference `wafertwin.analytics`; `kpis.json` is identical
//! (checked by `tests/parity.rs`). Sums run in event order with Python's
//! `sum()`, so the rounded KPIs match in every digit.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::hash::Hash;

use serde::{Deserialize, Serialize};
use wafertwin_core::{EventKind, SimEvent, product_of_lot};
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
    /// 1 - share of tool time DOWN or in PM (3 decimals).
    pub availability: f64,
    /// Failures.
    pub failures: usize,
    /// Mean time to repair in hours (2 decimals).
    pub mean_repair_h: Option<f64>,
    /// Sensor alarms.
    pub alarms: usize,
    /// Mean wait from queue to track-in in minutes (1 decimal).
    pub mean_queue_min: f64,
    /// Share of tool time in SETUP (3 decimals); only for groups whose tools were set up.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub setup_share: Option<f64>,
    /// Lots sent back for rework after a step run here; only when there were any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reworks: Option<usize>,
    /// Track-ins here after a critical queue time ran out; only when there were any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub queue_time_violations: Option<usize>,
    /// Condition monitoring alarms; only when there were any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub condition_alarms: Option<usize>,
    /// Maintenances after condition alarms (each averted a failure); only when there were any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub predictive_maintenances: Option<usize>,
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
    /// Rework events; only when there were any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reworks: Option<usize>,
    /// Critical queue time violations; only when there were any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub queue_time_violations: Option<usize>,
    /// AMHS vehicle performance; only with vehicle contention (`move_request` events).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transport: Option<Transport>,
    /// Due-date performance; only when due dates are given ([`with_delivery`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delivery: Option<Delivery>,
    /// Lots stored because their bay was full; only with bay buffers (`store` events).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub storage: Option<Storage>,
    /// Orders held back by release control; only with it (`lot_release`
    /// events with a value).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub release_hold: Option<ReleaseHold>,
}

/// Release control (CONWIP): how long planned releases waited to go in.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReleaseHold {
    /// Lots released.
    pub released: usize,
    /// Of those, the ones that waited.
    pub held: usize,
    /// Mean minutes waited, over all lots released (2 decimals).
    pub mean_hold_min: f64,
    /// Longest wait (2 decimals).
    pub max_hold_min: f64,
    /// Mean hours from the planned release to ship of the lots shipped: the
    /// cycle time plus the wait before release (2 decimals; none without
    /// shipped lots).
    pub mean_lead_time_h: Option<f64>,
}

/// Bay buffers: lots put into a stocker because their bay was full
/// (`store`), and how long they stayed (`retrieve`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Storage {
    /// Lots stored.
    pub stores: usize,
    /// Mean minutes from storing to retrieving, of the lots retrieved (2 decimals).
    pub mean_stored_min: Option<f64>,
    /// Longest such stay (2 decimals).
    pub max_stored_min: Option<f64>,
    /// Most lots in stockers at once.
    pub max_stored_lots: usize,
    /// Lots still stored at the end.
    pub stored_end: usize,
}

/// AMHS vehicles with vehicle contention: how long lots wait for one and how
/// busy they are. Moves count once loaded (`move_start` with a vehicle).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Transport {
    /// Loaded moves started.
    pub moves: usize,
    /// Vehicles that moved a lot.
    pub vehicles: usize,
    /// Mean minutes from `move_request` to loading (2 decimals).
    pub mean_wait_min: Option<f64>,
    /// Longest such wait (2 decimals).
    pub max_wait_min: Option<f64>,
    /// Mean minutes a vehicle drove empty to fetch a lot (2 decimals).
    pub mean_empty_min: Option<f64>,
    /// Mean minutes from loading to delivery, handling included (2 decimals).
    pub mean_move_min: Option<f64>,
    /// With rail blocking: mean minutes a lot's vehicle waited on the rail for
    /// the vehicles ahead, fetching and carrying it (2 decimals).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mean_blocked_min: Option<f64>,
    /// Share of vehicle time driving empty or loaded, over `vehicles` (3 decimals).
    pub vehicle_utilization: f64,
}

/// Due-date performance of the lots whose outcome is known at the end of the
/// run: shipped lots, and unshipped lots already past their due date.
/// Unshipped lots count, so a dispatcher cannot look punctual by starving old
/// lots; their lateness runs to the end of the run, a lower bound.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Delivery {
    /// Lots shipped or past their due date at the end of the run.
    pub lots_due: usize,
    /// Of those, lots shipped by their due date.
    pub lots_on_time: usize,
    /// Of those, lots shipped late or not shipped.
    pub lots_late: usize,
    /// Late lots not shipped by the end of the run.
    pub lots_late_unshipped: usize,
    /// `lots_on_time / lots_due` (3 decimals).
    pub on_time_share: Option<f64>,
    /// Mean of max(0, lateness) in hours (2 decimals).
    pub mean_tardiness_h: Option<f64>,
    /// Largest lateness in hours, negative when every lot was early (2 decimals).
    pub max_lateness_h: Option<f64>,
    /// Per product, sorted by id: lots whose id names one (`{product}-L{n}`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub products: Vec<ProductDelivery>,
}

/// Cycle time and due-date performance of one product's lots.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProductDelivery {
    /// Product id.
    pub product: String,
    /// Lots shipped.
    pub lots_shipped: usize,
    /// Mean release-to-ship time of the shipped lots in hours (2 decimals).
    pub mean_cycle_time_h: Option<f64>,
    /// As [`Delivery::lots_due`].
    pub lots_due: usize,
    /// As [`Delivery::lots_on_time`].
    pub lots_on_time: usize,
    /// As [`Delivery::on_time_share`].
    pub on_time_share: Option<f64>,
    /// As [`Delivery::mean_tardiness_h`].
    pub mean_tardiness_h: Option<f64>,
    /// As [`Delivery::max_lateness_h`].
    pub max_lateness_h: Option<f64>,
}

/// Lateness of the lots due and cycle times of the lots shipped, of one product or all.
#[derive(Default)]
struct Outcomes {
    lateness: Vec<f64>,
    on_time: usize,
    late_unshipped: usize,
    cycle: Vec<f64>,
}

fn hours(min: f64) -> f64 {
    py_round(min / 60.0, 2)
}

impl Outcomes {
    fn on_time_share(&self) -> Option<f64> {
        let n = self.lateness.len();
        (n > 0).then(|| py_round(self.on_time as f64 / n as f64, 3))
    }

    fn mean_tardiness_h(&self) -> Option<f64> {
        let n = self.lateness.len();
        (n > 0).then(|| hours(py_sum(self.lateness.iter().map(|&l| l.max(0.0))) / n as f64))
    }

    fn max_lateness_h(&self) -> Option<f64> {
        self.lateness.iter().copied().reduce(f64::max).map(hours)
    }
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

/// Group names by index, and each tool's group.
#[derive(Default)]
struct Groups<'e> {
    names: Vec<String>,
    index: HashMap<String, usize>,
    of_tool: HashMap<&'e str, usize>,
}

impl<'e> Groups<'e> {
    fn of(
        &mut self,
        tool: Option<&'e str>,
        group: &impl Fn(Option<&str>) -> Result<String, AnalyticsError>,
    ) -> Result<usize, AnalyticsError> {
        let tid = tool.unwrap_or("");
        if let Some(&g) = self.of_tool.get(tid) {
            return Ok(g);
        }
        let name = group(tool)?;
        let g = match self.index.get(&name) {
            Some(&g) => g,
            None => {
                self.index.insert(name.clone(), self.names.len());
                self.names.push(name);
                self.names.len() - 1
            }
        };
        self.of_tool.insert(tid, g);
        Ok(g)
    }
}

fn slot<T: Default>(v: &mut Vec<T>, g: usize) -> &mut T {
    if v.len() <= g {
        v.resize_with(g + 1, T::default);
    }
    &mut v[g]
}

/// Per-group values keyed by group name.
fn by_name<T>(names: &[String], values: Vec<T>) -> HashMap<String, T> {
    names.iter().cloned().zip(values).collect()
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
    let mut current: Ordered<&str, (Option<&str>, f64)> = Ordered::new(); // tool -> (state, since)
    let mut queued: HashMap<(Lot<'_>, Option<&str>), f64> = HashMap::new();
    let mut failed_at: HashMap<&str, f64> = HashMap::new();

    // Per group, by index: each tool's group is resolved once (large runs
    // have tens of millions of events).
    let mut groups = Groups::default();
    let mut group_of = |tool| groups.of(tool, &group);
    let mut in_state: Vec<HashMap<Option<&str>, f64>> = Vec::new(); // group -> state -> min
    let mut tools_in: Vec<Option<HashSet<&str>>> = Vec::new();
    let mut waits: Vec<Vec<f64>> = Vec::new();
    let mut repairs: Vec<Vec<f64>> = Vec::new();
    let mut failures: Vec<usize> = Vec::new();
    let mut alarms: Vec<usize> = Vec::new();
    let mut reworks: Vec<usize> = Vec::new();
    let mut violations: Vec<usize> = Vec::new();
    let mut condition_alarms: Vec<usize> = Vec::new();
    let mut maintenances: Vec<usize> = Vec::new();
    // transport with vehicle contention
    let mut requested: HashMap<Lot<'_>, f64> = HashMap::new();
    let mut loaded_at: HashMap<Lot<'_>, f64> = HashMap::new();
    let (mut waits_t, mut empties, mut moves_t) = (Vec::new(), Vec::new(), Vec::new());
    let mut blocked_t: Vec<f64> = Vec::new();
    let mut vehicles: HashSet<&str> = HashSet::new();
    let mut any_request = false;
    // bay buffers
    let (mut stores, mut stored, mut max_stored) = (0usize, 0usize, 0usize);
    let mut stays: Vec<f64> = Vec::new();
    // release control
    let mut holds: Vec<f64> = Vec::new();
    let mut held_for: HashMap<Option<&str>, f64> = HashMap::new();
    for e in events {
        let tool = e.tool_id.as_deref();
        match e.kind {
            EventKind::LotRelease => {
                release.insert(e.lot_id.as_deref(), e.t);
                if let Some(v) = e.value {
                    holds.push(v);
                    held_for.insert(e.lot_id.as_deref(), v);
                }
            }
            EventKind::LotShip => ship.insert(e.lot_id.as_deref(), e.t),
            EventKind::ToolState => {
                let g = group_of(tool)?;
                let tid = tool.unwrap_or("");
                slot(&mut tools_in, g).get_or_insert_with(HashSet::new).insert(tid);
                if let Some(&(state, since)) = current.get(&tid) {
                    *slot(&mut in_state, g).entry(state).or_insert(0.0) += e.t - since;
                }
                current.insert(tid, (e.state.as_deref(), e.t));
            }
            EventKind::Queue => {
                queued.insert((e.lot_id.as_deref(), e.step_id.as_deref()), e.t);
            }
            EventKind::TrackIn => {
                if let Some(t0) = queued.remove(&(e.lot_id.as_deref(), e.step_id.as_deref())) {
                    slot(&mut waits, group_of(tool)?).push(e.t - t0);
                }
            }
            EventKind::Failure => {
                *slot(&mut failures, group_of(tool)?) += 1;
                failed_at.insert(tool.unwrap_or(""), e.t);
            }
            EventKind::Repair => {
                if let Some(t0) = failed_at.remove(tool.unwrap_or("")) {
                    slot(&mut repairs, group_of(tool)?).push(e.t - t0);
                }
            }
            EventKind::Alarm => *slot(&mut alarms, group_of(tool)?) += 1,
            EventKind::Rework => *slot(&mut reworks, group_of(tool)?) += 1,
            EventKind::QueueTimeViolation => *slot(&mut violations, group_of(tool)?) += 1,
            EventKind::MoveRequest => {
                any_request = true;
                requested.insert(e.lot_id.as_deref(), e.t);
            }
            EventKind::Store => {
                stores += 1;
                stored += 1;
                max_stored = max_stored.max(stored);
            }
            EventKind::Retrieve => {
                stored = stored.saturating_sub(1);
                stays.extend(e.value);
            }
            EventKind::MoveStart => {
                if let Some(v) = e.vehicle_id.as_deref() {
                    vehicles.insert(v);
                    if let Some(t0) = requested.remove(&e.lot_id.as_deref()) {
                        waits_t.push(e.t - t0);
                    }
                    empties.push(e.value.unwrap_or(0.0));
                    loaded_at.insert(e.lot_id.as_deref(), e.t);
                }
            }
            EventKind::MoveEnd => {
                if let Some(t0) = loaded_at.remove(&e.lot_id.as_deref()) {
                    moves_t.push(e.t - t0);
                    blocked_t.extend(e.value);
                }
            }
            EventKind::ConditionAlarm => *slot(&mut condition_alarms, group_of(tool)?) += 1,
            EventKind::PredictiveMaintenance => *slot(&mut maintenances, group_of(tool)?) += 1,
            _ => {}
        }
    }
    for &(tid, (state, since)) in &current.items {
        // close the last interval of every tool
        *slot(&mut in_state, group_of(Some(tid))?).entry(state).or_insert(0.0) += horizon - since;
    }

    // back to maps by group name
    let names = groups.names;
    let tools_in: BTreeMap<String, HashSet<&str>> =
        names.iter().cloned().zip(tools_in).filter_map(|(g, s)| s.map(|s| (g, s))).collect();
    let in_state: HashMap<String, HashMap<Option<&str>, f64>> = by_name(&names, in_state);
    let waits: HashMap<String, Vec<f64>> = by_name(&names, waits);
    let repairs: HashMap<String, Vec<f64>> = by_name(&names, repairs);
    let failures: HashMap<String, usize> = by_name(&names, failures);
    let alarms: HashMap<String, usize> = by_name(&names, alarms);
    let (rework_total, violation_total) = (reworks.iter().sum::<usize>(), violations.iter().sum::<usize>());
    let reworks: HashMap<String, usize> = by_name(&names, reworks);
    let violations: HashMap<String, usize> = by_name(&names, violations);
    let condition_alarms: HashMap<String, usize> = by_name(&names, condition_alarms);
    let maintenances: HashMap<String, usize> = by_name(&names, maintenances);
    let some = |n: usize| (n > 0).then_some(n);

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
                availability: py_round(1.0 - share(g, "DOWN", n) - share(g, "PM", n), 3),
                failures: failures.get(g).copied().unwrap_or(0),
                mean_repair_h: repairs.get(g).filter(|r| !r.is_empty()).map(|r| py_round(mean(r) / 60.0, 2)),
                alarms: alarms.get(g).copied().unwrap_or(0),
                mean_queue_min: waits.get(g).filter(|w| !w.is_empty()).map_or(0.0, |w| py_round(mean(w), 1)),
                setup_share: in_state
                    .get(g)
                    .is_some_and(|m| m.contains_key(&Some("SETUP")))
                    .then(|| share(g, "SETUP", n)),
                reworks: reworks.get(g).copied().and_then(some),
                queue_time_violations: violations.get(g).copied().and_then(some),
                condition_alarms: condition_alarms.get(g).copied().and_then(some),
                predictive_maintenances: maintenances.get(g).copied().and_then(some),
            }
        })
        .collect();
    let days = if horizon != 0.0 { horizon / 1440.0 } else { 0.0 };
    // Python's max() keeps the first of equal maxima.
    let bottleneck = groups.iter().fold(None::<&GroupKpi>, |best, k| match best {
        Some(b) if b.utilization >= k.utilization => Some(b),
        _ => Some(k),
    });
    let transport = any_request.then(|| {
        let opt = |xs: &[f64], f: &dyn Fn(&[f64]) -> f64| (!xs.is_empty()).then(|| py_round(f(xs), 2));
        let busy = py_sum(empties.iter().copied()) + py_sum(moves_t.iter().copied());
        let n = vehicles.len();
        Transport {
            moves: empties.len(),
            vehicles: n,
            mean_wait_min: opt(&waits_t, &|xs| mean(xs)),
            max_wait_min: opt(&waits_t, &|xs| xs.iter().copied().fold(f64::NEG_INFINITY, f64::max)),
            mean_empty_min: opt(&empties, &|xs| mean(xs)),
            mean_move_min: opt(&moves_t, &|xs| mean(xs)),
            mean_blocked_min: opt(&blocked_t, &|xs| mean(xs)),
            vehicle_utilization: if n > 0 && horizon > 0.0 { py_round(busy / (n as f64 * horizon), 3) } else { 0.0 },
        }
    });
    let storage = (stores > 0).then(|| Storage {
        stores,
        mean_stored_min: (!stays.is_empty()).then(|| py_round(mean(&stays), 2)),
        max_stored_min: (!stays.is_empty())
            .then(|| py_round(stays.iter().copied().fold(f64::NEG_INFINITY, f64::max), 2)),
        max_stored_lots: max_stored,
        stored_end: stored,
    });
    let release_hold = (!holds.is_empty()).then(|| ReleaseHold {
        released: holds.len(),
        held: holds.iter().filter(|&&h| h > 0.0).count(),
        mean_hold_min: py_round(mean(&holds), 2),
        max_hold_min: py_round(holds.iter().copied().fold(0.0, f64::max), 2),
        mean_lead_time_h: {
            let lead: Vec<f64> =
                (ship.items.iter()).filter_map(|(lot, t)| Some(t - release.get(lot)? + held_for.get(lot)?)).collect();
            (!lead.is_empty()).then(|| py_round(mean(&lead) / 60.0, 2))
        },
    });
    Ok(Kpis {
        horizon_min: horizon,
        transport,
        storage,
        release_hold,
        lots_released: release.len(),
        lots_shipped: ship.items.len(),
        wip_end: release.len() as i64 - ship.items.len() as i64,
        mean_cycle_time_h: (!cts.is_empty()).then(|| py_round(mean(&cts) / 60.0, 2)),
        throughput_lots_per_day: if days != 0.0 { py_round(ship.items.len() as f64 / days, 2) } else { 0.0 },
        bottleneck: bottleneck.map(|b| b.tool_group.clone()),
        groups,
        reworks: some(rework_total),
        queue_time_violations: some(violation_total),
        delivery: None,
    })
}

/// [`Delivery`] of an event stream. `due_of(lot, release_t)` gives a lot's due
/// time; lots it returns `None` for are left out. Lots are taken in release
/// order and sums run in that order.
pub fn delivery(events: &[SimEvent], due_of: impl Fn(&str, f64) -> Option<f64>) -> Delivery {
    let horizon = events.iter().map(|e| e.t).reduce(f64::max).unwrap_or(0.0);
    let mut released: Vec<(&str, f64)> = Vec::new();
    let mut shipped: HashMap<&str, f64> = HashMap::new();
    for e in events {
        let Some(lot) = e.lot_id.as_deref() else { continue };
        match e.kind {
            EventKind::LotRelease => released.push((lot, e.t)),
            EventKind::LotShip => {
                shipped.insert(lot, e.t);
            }
            _ => {}
        }
    }
    let mut all = Outcomes::default();
    let mut by_product: BTreeMap<&str, Outcomes> = BTreeMap::new();
    for (lot, release) in released {
        let mut product = product_of_lot(lot).map(|p| by_product.entry(p).or_default());
        if let (Some(&t), Some(p)) = (shipped.get(lot), product.as_mut()) {
            p.cycle.push(t - release);
        }
        let Some(due) = due_of(lot, release) else { continue };
        let (done, on_time, unshipped) = match shipped.get(lot) {
            Some(&t) => (t, t <= due, false),
            None if horizon > due => (horizon, false, true),
            None => continue,
        };
        for o in std::iter::once(&mut all).chain(product) {
            o.lateness.push(done - due);
            o.on_time += usize::from(on_time);
            o.late_unshipped += usize::from(unshipped);
        }
    }
    let n = all.lateness.len();
    Delivery {
        lots_due: n,
        lots_on_time: all.on_time,
        lots_late: n - all.on_time,
        lots_late_unshipped: all.late_unshipped,
        on_time_share: all.on_time_share(),
        mean_tardiness_h: all.mean_tardiness_h(),
        max_lateness_h: all.max_lateness_h(),
        products: by_product
            .into_iter()
            .map(|(product, o)| ProductDelivery {
                product: product.to_string(),
                lots_shipped: o.cycle.len(),
                mean_cycle_time_h: (!o.cycle.is_empty())
                    .then(|| hours(py_sum(o.cycle.iter().copied()) / o.cycle.len() as f64)),
                lots_due: o.lateness.len(),
                lots_on_time: o.on_time,
                on_time_share: o.on_time_share(),
                mean_tardiness_h: o.mean_tardiness_h(),
                max_lateness_h: o.max_lateness_h(),
            })
            .collect(),
    }
}

/// [`compute`] plus [`delivery`].
pub fn with_delivery(
    events: &[SimEvent],
    tool_group_of: Option<&BTreeMap<String, String>>,
    due_of: impl Fn(&str, f64) -> Option<f64>,
) -> Result<Kpis, AnalyticsError> {
    let mut kpis = compute(events, tool_group_of)?;
    kpis.delivery = Some(delivery(events, due_of));
    Ok(kpis)
}

/// `kpis.json` as the Python reference writes it (`model_dump_json(indent=2)`).
pub fn to_json(kpis: &Kpis) -> String {
    serde_json::to_string_pretty(kpis).expect("KPIs serialize")
}
