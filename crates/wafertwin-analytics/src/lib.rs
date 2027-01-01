//! wafertwin-analytics (M9): KPIs from a [`SimEvent`] stream (sim or live).
//!
//! Port of the Python reference `wafertwin.analytics`; `kpis.json` is identical
//! (checked by `tests/parity.rs`). Sums run in event order with Python's
//! `sum()`, so the rounded KPIs match in every digit.
//!
//! [`compute`] takes all events at once; [`Kpi`] takes them one by one (a
//! streamed run, a live source):
//!
//! ```
//! use wafertwin_core::{EventKind, SimEvent};
//!
//! let lot = |t, kind| SimEvent::new(t, kind).with(|e| e.lot_id = Some("P-L00000".into()));
//! let events = [lot(0.0, EventKind::LotRelease), lot(600.0, EventKind::LotShip)];
//! let kpis = wafertwin_analytics::compute(&events, None)?;
//! assert_eq!((kpis.lots_shipped, kpis.mean_cycle_time_h), (1, Some(10.0)));
//!
//! let mut kpi = wafertwin_analytics::Kpi::new(None);
//! for e in &events {
//!     kpi.push(e)?;
//! }
//! assert_eq!(kpi.finish()?, kpis);
//! # Ok::<(), wafertwin_analytics::AnalyticsError>(())
//! ```

use std::collections::{BTreeMap, HashMap, HashSet};
use std::hash::Hash;

use serde::{Deserialize, Serialize};
use wafertwin_core::{EventKind, Name, SimEvent, product_of_lot};
use wafertwin_numeric::{py_round, py_sum};

mod logs;
pub use logs::{FailureLog, LogAgreement, LogShare, Service, SilentTool, service_draft, silent_tools};
mod reliability;
pub use reliability::{
    FailureFit, FitOptions, PmClock, RepairAge, combined_start_p, fit_failures, fit_failures_in, fit_failures_with,
};
mod repairs;
pub use repairs::{Bound, MajorFit, RepairFit, apply_fit, apply_fit_at, apply_fits_at};
mod pm_plan;
pub use pm_plan::{PmAdvice, PmGroup, PmPlan, PmPlanOptions, plan_pm};
mod spread;
pub use spread::{FrequentFailer, ToolShare, ToolSpread, frequent_failers};
mod down_times;
pub use down_times::{DownTimes, down_times, down_times_in, down_times_of};
mod pm_overlap;
pub use pm_overlap::{PmOverlap, pm_overlaps, pm_overlaps_in};
mod select;
pub use select::{
    Criterion, ModelChoice, SelectOptions, SelectedFit, select_failure_models, select_failure_models_in,
    select_failure_models_with,
};

/// `f` over `items` on the available cores, results in the items' order.
pub(crate) fn par_map<T: Sync, U: Send>(items: &[T], f: impl Fn(&T) -> U + Sync) -> Vec<U> {
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get()).min(items.len()).max(1);
    if threads == 1 {
        return items.iter().map(f).collect();
    }
    let chunk = items.len().div_ceil(threads);
    let f = &f;
    std::thread::scope(|s| {
        let handles: Vec<_> =
            items.chunks(chunk).map(|c| s.spawn(move || c.iter().map(f).collect::<Vec<U>>())).collect();
        handles.into_iter().flat_map(|h| h.join().expect("worker panicked")).collect()
    })
}

/// KPIs of one tool group.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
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
    /// Share of tool time BLOCKED by a full port (3 decimals); only for groups whose tools were blocked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blocked_share: Option<f64>,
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
    /// Of those, the ones answering a false alarm (no failure was coming:
    /// the tool's latest condition alarm had no `value`); only when there were any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub false_alarm_maintenances: Option<usize>,
    /// Lots scrapped by failures here (`lot_scrap`); only when there were any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lots_scrapped: Option<usize>,
    /// Failures that damaged the tool (`EquipmentType::major_failure`); only when there were any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub major_failures: Option<usize>,
}

/// Fab KPIs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Kpis {
    /// Time of the last event.
    pub horizon_min: f64,
    /// Lots released.
    pub lots_released: usize,
    /// Lots shipped.
    pub lots_shipped: usize,
    /// Released minus shipped and scrapped.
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
    /// Lots scrapped (`lot_scrap`); only when there were any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lots_scrapped: Option<usize>,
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
    /// Bays' own intrabay vehicles; only with them (`intrabay_move` events).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub intrabay: Option<Intrabay>,
    /// Orders held back by release control; only with it (`lot_release`
    /// events with a value).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub release_hold: Option<ReleaseHold>,
}

/// Release control (CONWIP): how long planned releases waited to go in.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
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
#[non_exhaustive]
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

/// Each bay's own vehicles on its intrabay rail: how long lots wait for one
/// (`intrabay_move` events, one a ride).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Intrabay {
    /// Rides between a bay's port and a tool's load port.
    pub moves: usize,
    /// Vehicles that took a lot.
    pub vehicles: usize,
    /// Mean minutes a lot waited for one (2 decimals).
    pub mean_wait_min: f64,
    /// Longest such wait (2 decimals).
    pub max_wait_min: f64,
    /// With intrabay blocking: mean minutes a ride's vehicle waited on the
    /// rail for the vehicles ahead (`intrabay_arrive` events; 2 decimals).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mean_blocked_min: Option<f64>,
}

/// AMHS vehicles with vehicle contention: how long lots wait for one and how
/// busy they are. Moves count once loaded (`move_start` with a vehicle).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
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
#[non_exhaustive]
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
#[non_exhaustive]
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
#[non_exhaustive]
pub enum AnalyticsError {
    /// A tool is missing from the tool-to-group map.
    #[error("tool {0:?} has no tool group")]
    UnknownTool(String),
    /// A key given a restoration has no tools in the events.
    #[error("key {0:?} has no tools in the events")]
    UnknownKey(String),
    /// A log does not carry on where the one before ends
    /// ([`FailureLog::then`]).
    #[error("{0}")]
    LogOrder(String),
}

/// A map that remembers the order keys were first inserted (a Python dict).
struct Ordered<K, V> {
    index: HashMap<K, usize>,
    items: Vec<(K, V)>,
}

impl<K: Hash + Eq + Clone, V> Ordered<K, V> {
    fn new() -> Self {
        Self { index: HashMap::new(), items: Vec::new() }
    }

    fn insert(&mut self, k: K, v: V) {
        match self.index.get(&k) {
            Some(&i) => self.items[i].1 = v,
            None => {
                self.index.insert(k.clone(), self.items.len());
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
struct Groups {
    /// Tool id -> group; `None`: a tool's group is its id up to the last `-`.
    map: Option<BTreeMap<String, String>>,
    names: Vec<String>,
    index: HashMap<String, usize>,
    of_tool: HashMap<Name, usize>,
}

impl Groups {
    fn of(&mut self, tool: &Name) -> Result<usize, AnalyticsError> {
        if let Some(&g) = self.of_tool.get(tool) {
            return Ok(g);
        }
        let tid: &str = tool;
        let name = match &self.map {
            Some(m) => m.get(tid).cloned().ok_or_else(|| AnalyticsError::UnknownTool(tid.into()))?,
            None => tid.rsplit_once('-').map_or(tid, |(g, _)| g).to_string(),
        };
        let g = match self.index.get(&name) {
            Some(&g) => g,
            None => {
                self.index.insert(name.clone(), self.names.len());
                self.names.push(name);
                self.names.len() - 1
            }
        };
        self.of_tool.insert(tool.clone(), g);
        Ok(g)
    }
}

/// A lot (or none).
type Lot = Option<Name>;

/// KPIs computed event by event, for streams too long to hold: [`Self::push`]
/// every event in time order, then [`Self::finish`]. The same numbers as
/// [`compute`] / [`with_delivery`] on the whole stream.
pub struct Kpi {
    horizon: Option<f64>,
    empty: Name,
    groups: Groups,
    release: HashMap<Lot, f64>,
    /// Lots released in order (for delivery).
    released: Vec<(Name, f64)>,
    ship: Ordered<Lot, f64>,
    current: Ordered<Name, (Option<Name>, f64)>, // tool -> (state, since)
    queued: HashMap<(Lot, Option<Name>), f64>,
    failed_at: HashMap<Name, f64>,
    in_state: Vec<HashMap<Option<Name>, f64>>, // group -> state -> min
    tools_in: Vec<Option<HashSet<Name>>>,
    waits: Vec<Vec<f64>>,
    repairs: Vec<Vec<f64>>,
    failures: Vec<usize>,
    major_failures: Vec<usize>,
    scrapped: Vec<usize>,
    alarms: Vec<usize>,
    reworks: Vec<usize>,
    violations: Vec<usize>,
    condition_alarms: Vec<usize>,
    maintenances: Vec<usize>,
    false_maintenances: Vec<usize>,
    /// Per tool: whether its latest condition alarm was a false one.
    false_alarm: HashMap<Name, bool>,
    // transport with vehicle contention
    requested: HashMap<Lot, f64>,
    loaded_at: HashMap<Lot, f64>,
    waits_t: Vec<f64>,
    empties: Vec<f64>,
    moves_t: Vec<f64>,
    blocked_t: Vec<f64>,
    vehicles: HashSet<Name>,
    any_request: bool,
    // intrabay vehicles
    ib_waits: Vec<f64>,
    ib_vehicles: HashSet<Name>,
    ib_blocked: Vec<f64>,
    // bay buffers
    stores: usize,
    stored: usize,
    max_stored: usize,
    stays: Vec<f64>,
    // release control
    holds: Vec<f64>,
    held_for: HashMap<Lot, f64>,
}

impl Kpi {
    /// An empty accumulator. `tool_group_of` maps tool id -> group; when it is
    /// `None` or empty, a tool's group is its id up to the last `-`.
    pub fn new(tool_group_of: Option<&BTreeMap<String, String>>) -> Self {
        Self {
            horizon: None,
            empty: "".into(),
            groups: Groups { map: tool_group_of.filter(|m| !m.is_empty()).cloned(), ..Groups::default() },
            release: HashMap::new(),
            released: Vec::new(),
            ship: Ordered::new(),
            current: Ordered::new(),
            queued: HashMap::new(),
            failed_at: HashMap::new(),
            in_state: Vec::new(),
            tools_in: Vec::new(),
            waits: Vec::new(),
            repairs: Vec::new(),
            failures: Vec::new(),
            major_failures: Vec::new(),
            scrapped: Vec::new(),
            alarms: Vec::new(),
            reworks: Vec::new(),
            violations: Vec::new(),
            condition_alarms: Vec::new(),
            maintenances: Vec::new(),
            false_maintenances: Vec::new(),
            false_alarm: HashMap::new(),
            requested: HashMap::new(),
            loaded_at: HashMap::new(),
            waits_t: Vec::new(),
            empties: Vec::new(),
            moves_t: Vec::new(),
            blocked_t: Vec::new(),
            vehicles: HashSet::new(),
            any_request: false,
            ib_waits: Vec::new(),
            ib_vehicles: HashSet::new(),
            ib_blocked: Vec::new(),
            stores: 0,
            stored: 0,
            max_stored: 0,
            stays: Vec::new(),
            holds: Vec::new(),
            held_for: HashMap::new(),
        }
    }

    /// Takes in the next event.
    pub fn push(&mut self, e: &SimEvent) -> Result<(), AnalyticsError> {
        self.horizon = Some(self.horizon.map_or(e.t, |h| h.max(e.t)));
        let tool = e.tool_id.as_ref().unwrap_or(&self.empty).clone();
        let lot = e.lot_id.clone();
        match e.kind {
            EventKind::LotRelease => {
                self.release.insert(lot.clone(), e.t);
                if let Some(l) = &lot {
                    self.released.push((l.clone(), e.t));
                }
                if let Some(v) = e.value {
                    self.holds.push(v);
                    self.held_for.insert(lot, v);
                }
            }
            EventKind::LotShip => self.ship.insert(lot, e.t),
            EventKind::LotScrap => *slot(&mut self.scrapped, self.groups.of(&tool)?) += 1,
            EventKind::ToolState => {
                let g = self.groups.of(&tool)?;
                slot(&mut self.tools_in, g).get_or_insert_with(HashSet::new).insert(tool.clone());
                if let Some((state, since)) = self.current.get(&tool) {
                    *slot(&mut self.in_state, g).entry(state.clone()).or_insert(0.0) += e.t - since;
                }
                self.current.insert(tool, (e.state.clone(), e.t));
            }
            EventKind::Queue => {
                self.queued.insert((lot, e.step_id.clone()), e.t);
            }
            EventKind::TrackIn => {
                if let Some(t0) = self.queued.remove(&(lot, e.step_id.clone())) {
                    let g = self.groups.of(&tool)?;
                    slot(&mut self.waits, g).push(e.t - t0);
                }
            }
            EventKind::Failure => {
                *slot(&mut self.failures, self.groups.of(&tool)?) += 1;
                if e.value.is_some() {
                    *slot(&mut self.major_failures, self.groups.of(&tool)?) += 1;
                }
                self.failed_at.insert(tool, e.t);
            }
            EventKind::Repair => {
                if let Some(t0) = self.failed_at.remove(&tool) {
                    let g = self.groups.of(&tool)?;
                    slot(&mut self.repairs, g).push(e.t - t0);
                }
            }
            EventKind::Alarm => *slot(&mut self.alarms, self.groups.of(&tool)?) += 1,
            EventKind::Rework => *slot(&mut self.reworks, self.groups.of(&tool)?) += 1,
            EventKind::QueueTimeViolation => *slot(&mut self.violations, self.groups.of(&tool)?) += 1,
            EventKind::MoveRequest => {
                self.any_request = true;
                self.requested.insert(lot, e.t);
            }
            EventKind::Store => {
                self.stores += 1;
                self.stored += 1;
                self.max_stored = self.max_stored.max(self.stored);
            }
            EventKind::Retrieve => {
                self.stored = self.stored.saturating_sub(1);
                self.stays.extend(e.value);
            }
            EventKind::IntrabayArrive => self.ib_blocked.push(e.value.unwrap_or(0.0)),
            EventKind::IntrabayMove => {
                self.ib_waits.push(e.value.unwrap_or(0.0));
                if let Some(v) = &e.vehicle_id {
                    self.ib_vehicles.insert(v.clone());
                }
            }
            EventKind::MoveStart => {
                if let Some(v) = &e.vehicle_id {
                    self.vehicles.insert(v.clone());
                    if let Some(t0) = self.requested.remove(&lot) {
                        self.waits_t.push(e.t - t0);
                    }
                    self.empties.push(e.value.unwrap_or(0.0));
                    self.loaded_at.insert(lot, e.t);
                }
            }
            EventKind::MoveEnd => {
                if let Some(t0) = self.loaded_at.remove(&lot) {
                    self.moves_t.push(e.t - t0);
                    self.blocked_t.extend(e.value);
                }
            }
            EventKind::ConditionAlarm => {
                *slot(&mut self.condition_alarms, self.groups.of(&tool)?) += 1;
                self.false_alarm.insert(tool, e.value.is_none());
            }
            EventKind::PredictiveMaintenance => {
                let g = self.groups.of(&tool)?;
                *slot(&mut self.maintenances, g) += 1;
                if self.false_alarm.get(&tool).copied().unwrap_or(false) {
                    *slot(&mut self.false_maintenances, g) += 1;
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// The KPIs of the events taken in, without delivery.
    pub fn finish(self) -> Result<Kpis, AnalyticsError> {
        self.finish_with(None::<fn(&str, f64) -> Option<f64>>)
    }

    /// The KPIs with [`Delivery`]: `due_of(lot, release_t)` as for [`delivery`].
    pub fn finish_with_delivery(self, due_of: impl Fn(&str, f64) -> Option<f64>) -> Result<Kpis, AnalyticsError> {
        self.finish_with(Some(due_of))
    }

    fn finish_with(mut self, due_of: Option<impl Fn(&str, f64) -> Option<f64>>) -> Result<Kpis, AnalyticsError> {
        let horizon = self.horizon.unwrap_or(0.0);
        for (tid, (state, since)) in std::mem::take(&mut self.current.items) {
            // close the last interval of every tool
            let g = self.groups.of(&tid)?;
            *slot(&mut self.in_state, g).entry(state).or_insert(0.0) += horizon - since;
        }

        // back to maps by group name
        let names = std::mem::take(&mut self.groups.names);
        let tools_in: BTreeMap<String, HashSet<Name>> =
            names.iter().cloned().zip(self.tools_in).filter_map(|(g, s)| s.map(|s| (g, s))).collect();
        let in_state: HashMap<String, HashMap<Option<Name>, f64>> = by_name(&names, self.in_state);
        let waits: HashMap<String, Vec<f64>> = by_name(&names, self.waits);
        let repairs: HashMap<String, Vec<f64>> = by_name(&names, self.repairs);
        let failures: HashMap<String, usize> = by_name(&names, self.failures);
        let major_failures: HashMap<String, usize> = by_name(&names, self.major_failures);
        let alarms: HashMap<String, usize> = by_name(&names, self.alarms);
        let (rework_total, violation_total) =
            (self.reworks.iter().sum::<usize>(), self.violations.iter().sum::<usize>());
        let reworks: HashMap<String, usize> = by_name(&names, self.reworks);
        let violations: HashMap<String, usize> = by_name(&names, self.violations);
        let condition_alarms: HashMap<String, usize> = by_name(&names, self.condition_alarms);
        let maintenances: HashMap<String, usize> = by_name(&names, self.maintenances);
        let false_maintenances: HashMap<String, usize> = by_name(&names, self.false_maintenances);
        let scrap_total = self.scrapped.iter().sum::<usize>();
        let scrapped: HashMap<String, usize> = by_name(&names, self.scrapped);
        let some = |n: usize| (n > 0).then_some(n);

        let share = |g: &str, state: &str, n: usize| -> f64 {
            if horizon == 0.0 {
                return 0.0;
            }
            let t = in_state.get(g).and_then(|m| m.get(&Some(Name::from(state)))).copied().unwrap_or(0.0);
            py_round(t / (n as f64 * horizon), 3)
        };
        let mean = |xs: &[f64]| py_sum(xs.iter().copied()) / xs.len() as f64;

        let release = &self.release;
        let ship = &self.ship;
        let cts: Vec<f64> = ship.items.iter().filter_map(|(lot, t)| release.get(lot).map(|r| t - r)).collect();
        let setup: Option<Name> = Some("SETUP".into());
        let blocked: Option<Name> = Some("BLOCKED".into());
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
                    setup_share: in_state.get(g).is_some_and(|m| m.contains_key(&setup)).then(|| share(g, "SETUP", n)),
                    blocked_share: in_state
                        .get(g)
                        .is_some_and(|m| m.contains_key(&blocked))
                        .then(|| share(g, "BLOCKED", n)),
                    reworks: reworks.get(g).copied().and_then(some),
                    queue_time_violations: violations.get(g).copied().and_then(some),
                    condition_alarms: condition_alarms.get(g).copied().and_then(some),
                    predictive_maintenances: maintenances.get(g).copied().and_then(some),
                    false_alarm_maintenances: false_maintenances.get(g).copied().and_then(some),
                    lots_scrapped: scrapped.get(g).copied().and_then(some),
                    major_failures: major_failures.get(g).copied().and_then(some),
                }
            })
            .collect();
        let days = if horizon != 0.0 { horizon / 1440.0 } else { 0.0 };
        // Python's max() keeps the first of equal maxima.
        let bottleneck = groups.iter().fold(None::<&GroupKpi>, |best, k| match best {
            Some(b) if b.utilization >= k.utilization => Some(b),
            _ => Some(k),
        });
        let transport = self.any_request.then(|| {
            let opt = |xs: &[f64], f: &dyn Fn(&[f64]) -> f64| (!xs.is_empty()).then(|| py_round(f(xs), 2));
            let busy = py_sum(self.empties.iter().copied()) + py_sum(self.moves_t.iter().copied());
            let n = self.vehicles.len();
            Transport {
                moves: self.empties.len(),
                vehicles: n,
                mean_wait_min: opt(&self.waits_t, &|xs| mean(xs)),
                max_wait_min: opt(&self.waits_t, &|xs| xs.iter().copied().fold(f64::NEG_INFINITY, f64::max)),
                mean_empty_min: opt(&self.empties, &|xs| mean(xs)),
                mean_move_min: opt(&self.moves_t, &|xs| mean(xs)),
                mean_blocked_min: opt(&self.blocked_t, &|xs| mean(xs)),
                vehicle_utilization: if n > 0 && horizon > 0.0 {
                    py_round(busy / (n as f64 * horizon), 3)
                } else {
                    0.0
                },
            }
        });
        let storage = (self.stores > 0).then(|| Storage {
            stores: self.stores,
            mean_stored_min: (!self.stays.is_empty()).then(|| py_round(mean(&self.stays), 2)),
            max_stored_min: (!self.stays.is_empty())
                .then(|| py_round(self.stays.iter().copied().fold(f64::NEG_INFINITY, f64::max), 2)),
            max_stored_lots: self.max_stored,
            stored_end: self.stored,
        });
        let intrabay = (!self.ib_waits.is_empty()).then(|| Intrabay {
            moves: self.ib_waits.len(),
            vehicles: self.ib_vehicles.len(),
            mean_wait_min: py_round(mean(&self.ib_waits), 2),
            max_wait_min: py_round(self.ib_waits.iter().copied().fold(0.0, f64::max), 2),
            mean_blocked_min: (!self.ib_blocked.is_empty()).then(|| py_round(mean(&self.ib_blocked), 2)),
        });
        let held_for = &self.held_for;
        let release_hold = (!self.holds.is_empty()).then(|| ReleaseHold {
            released: self.holds.len(),
            held: self.holds.iter().filter(|&&h| h > 0.0).count(),
            mean_hold_min: py_round(mean(&self.holds), 2),
            max_hold_min: py_round(self.holds.iter().copied().fold(0.0, f64::max), 2),
            mean_lead_time_h: {
                let lead: Vec<f64> = (ship.items.iter())
                    .filter_map(|(lot, t)| Some(t - release.get(lot)? + held_for.get(lot)?))
                    .collect();
                (!lead.is_empty()).then(|| py_round(mean(&lead) / 60.0, 2))
            },
        });
        let delivery = due_of.map(|due_of| {
            let shipped: HashMap<&str, f64> =
                ship.items.iter().filter_map(|(lot, t)| lot.as_deref().map(|l| (l, *t))).collect();
            delivery_of(self.released.iter().map(|(l, t)| (&**l, *t)), &shipped, horizon, due_of)
        });
        Ok(Kpis {
            horizon_min: horizon,
            transport,
            storage,
            intrabay,
            release_hold,
            lots_released: release.len(),
            lots_shipped: ship.items.len(),
            wip_end: release.len() as i64 - ship.items.len() as i64 - scrap_total as i64,
            mean_cycle_time_h: (!cts.is_empty()).then(|| py_round(mean(&cts) / 60.0, 2)),
            throughput_lots_per_day: if days != 0.0 { py_round(ship.items.len() as f64 / days, 2) } else { 0.0 },
            bottleneck: bottleneck.map(|b| b.tool_group.clone()),
            groups,
            reworks: some(rework_total),
            lots_scrapped: some(scrap_total),
            queue_time_violations: some(violation_total),
            delivery,
        })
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
    let mut k = Kpi::new(tool_group_of);
    for e in events {
        k.push(e)?;
    }
    k.finish()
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
    delivery_of(released.into_iter(), &shipped, horizon, due_of)
}

fn delivery_of<'a>(
    released: impl Iterator<Item = (&'a str, f64)>,
    shipped: &HashMap<&str, f64>,
    horizon: f64,
    due_of: impl Fn(&str, f64) -> Option<f64>,
) -> Delivery {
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
    let mut k = Kpi::new(tool_group_of);
    for e in events {
        k.push(e)?;
    }
    k.finish_with_delivery(due_of)
}

/// `kpis.json` as the Python reference writes it (`model_dump_json(indent=2)`).
pub fn to_json(kpis: &Kpis) -> String {
    serde_json::to_string_pretty(kpis).expect("KPIs serialize")
}
