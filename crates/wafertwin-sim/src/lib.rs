//! wafertwin-sim (M7): discrete-event simulation from lot release to ship.
//!
//! A heap of timed events, no simulation library. Modelled now: lot release
//! at a steady rate, re-entrant routes, batching with a maximum wait
//! (`Scenario::max_batch_wait_min`) or a look-ahead (`Scenario::batch_policy`,
//! see [`BatchPolicy`]), a pluggable dispatcher (built-ins:
//! [`dispatch::BUILT_IN`]; due dates from `ProductSpec::due_flow_factor`), AMHS transport
//! time, tool breakdowns, preventive maintenance (`EquipmentType::pm`, time or
//! wafer-counter based), per-lot sampling (`Step::sampling_probability`) and
//! lot priorities (`ProductSpec::priority`, `ProductSpec::super_hot`) and
//! setups (`Step::setup`, `EquipmentType::setup_changes`), rework
//! (`Step::rework_probability`) and critical queue times
//! (`Step::queue_time_limit`).
//!
//! After a step with rework a lot goes back to `Step::rework_to` with its
//! probability (one random stream per run, `tool_rng(seed, "lots",
//! "rework")`, drawn only at such steps) and runs the steps from there again;
//! the event `rework` names the step it leaves. A critical queue time starts
//! when a lot tracks out of its step without rework and ends when the lot
//! tracks in at `QueueTimeLimit::to_step`; tracking in later records a
//! `queue_time_violation` (value: minutes over the limit), nothing else
//! changes. Dispatchers see the deadline as `QueueEntry::queue_deadline_t`. A
//! rework back to or before a window's start step ends the window, which
//! starts again when the lot repeats that step; a window whose end step the
//! lot skips (sampling) ends unchecked.
//!
//! Start control (`QueueTimeLimit::max_lots`): at most that many lots may be
//! between joining the queue of a window's start step and tracking in at its
//! end step (or leaving the window otherwise: rework to or before the start,
//! skipping the end, shipping). A lot that arrives at the start step while
//! the window is full waits in front of the queue (after its `queue` event,
//! unseen by dispatchers) until a lot leaves; held lots go in by rank, then
//! arrival, keeping their arrival time.
//!
//! A PM that falls due while its tool is processing or down waits until the
//! tool would turn idle; a failure that falls during a PM starts when the PM
//! ends. A lot skips a sampled step with probability 1 - p (one random stream
//! per run, `tool_rng(seed, "lots", "sampling")`), so its due date and
//! remaining process time use the expected times (`Step::expected_min`).
//!
//! A queue is kept in priority order: super hot lots first, then by
//! `ProductSpec::priority`, then by arrival. The dispatcher sees only the lots
//! of the highest rank in the queue and picks among them by its rule; the lot
//! at the head decides the batch's step, as before. A super hot lot never waits
//! for a fuller batch, and while it is in transit its destination group keeps
//! one free tool for it: other lots start only while more tools are free than
//! super hot lots are on their way. With all priorities at 0 and no super hot
//! lots the run is the same as without priorities.
//!
//! A job whose step needs a setup state the tool is not in (or any job of a
//! `setup_always` step) starts with state `SETUP` for the change's time (the
//! equipment type's setup matrix, else `Step::setup_min`), then `PROD`; its
//! lots track in when the setup starts. A failure during the setup delays it
//! like processing. In groups with setups a free tool already in the head
//! lot's state is loaded first, dispatchers see each lot's
//! `QueueEntry::setup_min` for that tool, and the batch runs the step of the
//! first lot picked. Groups without setups run as before.
//!
//! LTL dedication (`Step::dedicated_to`): a lot runs the step only on the
//! tool that ran its last pass of the named earlier step; a lot that skipped
//! that step (sampling) runs on any tool. In such groups a free tool is
//! loaded with the queue's foremost lot it may run (a tool already in that
//! lot's setup state first on a tie), batch waits count only the lots it may
//! run, and the dispatcher sees the top rank of those lots. A lot waits for
//! its tool while it is busy, down or in PM.
//!
//! Recipe times: a step whose `Step::recipe_id` names a recipe with
//! `Recipe::time_min` or `Recipe::wafer_time_min` takes `time_min` +
//! `wafer_time_min` x the job's wafers (all lots of the batch), with the
//! step's `process_time_offset_min` around it; `Step::process_time_min`
//! stays the planning time (due dates, remaining time, capacity).
//!
//! Setup campaigns: a change of state whose matrix entry has
//! `SetupChange::min_runs` n > 1 counts its job as the campaign's first run;
//! for the next n - 1 jobs the tool takes only lots that keep its state (or
//! need none) from the top rank of the queue, while any wait there. When none
//! wait it may change early (no idling for a campaign); a new change starts a
//! new campaign. Jobs, not lots, count as runs.
//!
//! Random times: a step with `Step::process_time_offset_min` takes a uniform
//! time within its mean +/- the offset per job, a PM plan with
//! `Maintenance::duration_offset_h` likewise, and a product with
//! `ReleaseDist::Exponential` releases its lots at exponential intervals of
//! the same mean (first lot at 0). Each tool draws from its own streams
//! (`tool_rng(seed, tool, "process")`, `"pm"`), each product from
//! `tool_rng(seed, product, "release")`; without offsets nothing is drawn.
//!
//! Vehicle contention (`Scenario::vehicle_contention`): a move asks for one
//! of the AMHS graph's `vehicles` (`move_request`). The lot of the highest
//! rank that asked first gets the free vehicle nearest to it; the vehicle
//! drives empty to the lot's bay (no time from or to the line's start, none
//! with a fixed `transport_min`), loads it (`move_start` with `vehicle_id` and
//! `value` = empty minutes), delivers it (`move_end`) and is free again at
//! that bay. Vehicles start spread over the bays in turn and do not block
//! each other on the rail.
//!
//! The line's stocker: when the AMHS graph has a stocker port
//! (`wafertwin_amhs::add_stocker`), the first one is where lots are released
//! and where they go after their last step; they ship on arrival there. Moves
//! from and to it take their rail time, empty runs included.
//!
//! Release control (`Scenario::release_control`): the planned releases are
//! orders; one waits while the line is full and goes in when it is not
//! (first planned, first released; `lot_release.value` = minutes it waited,
//! 0 when it went in on time). Full: `wip_lots` lots between release and
//! ship (CONWIP), or the bottleneck's work not yet started at `bottleneck_h`
//! hours a tool or more (workload regulation). That work is the sum over
//! the lots in the line of the expected minutes per lot
//! (`expected_min / batch_size_lots`) of their bottleneck steps from the
//! current one on; a track-in at a step sets it to the steps after it, a
//! rework to the steps from the rework step on. The check runs when a lot
//! ships and, after a track-in lowered the work, at the same time step.
//! Due dates count from the actual release. Look-ahead batching still
//! expects the releases at their planned times.
//!
//! Bay buffers (`Scenario::bay_buffer`): a bay holds `BayBuffer::capacity`
//! of its tools' count in lots, counting those queued or held there and those
//! on their way; a track-in frees a place. A lot whose bay is full when its move starts goes to the stocker
//! nearest to the bay (the shortest rail from the stocker to the bay; every
//! stocker port of the AMHS graph counts, the line's included): `move_end`
//! there, then `store` (`location` = the stocker, `step_id` = its next
//! step). When a place frees, the stored lot of the highest rank stored first
//! leaves (`retrieve`, `value` = minutes stored) and moves to the bay. Super
//! hot lots always go to the bay. Without it nothing changes.
//! `BayBuffer::stocker_lots` caps a stocker's lots (those on their way
//! included). `BayBuffer::handling_min`: each stocker's `BayBuffer::cranes`
//! store and retrieve one lot at a time each (first come, first served, on
//! the crane free first); `store` comes when a crane has put the lot away,
//! `retrieve` when it has handed it out (its bay place is kept from the
//! retrieval's request). A lot goes to the stocker with room where the
//! cranes' backlog plus the rail minutes from it to the bay is least, the
//! nearest of equals (without handling: the nearest with room); never to one
//! farther than the stocker it is in. With all full it goes to the bay.
//!
//! Intrabay rails: a tool with a load port in the AMHS graph (a `port` node
//! with its `tool_id`, e.g. from `wafertwin_amhs::add_intrabay`) gets its lots
//! from its bay's port: a job starts processing that many minutes (handling
//! plus rail time) after track-in, the tool in state `LOAD` meanwhile (or
//! `SETUP`, whichever is longer), and a lot's next move is longer by the way
//! back from the load port. No vehicles are needed on intrabay rails.
//!
//! Breakdowns follow each equipment type's reliability model in calendar
//! time. A tool that fails while processing is preempted: its batch resumes
//! after the repair (preempt-resume), so no lot is scrapped.
//!
//! Condition monitoring (`EquipmentType::monitoring`, ADR 0007): a failure
//! the monitoring detects gets a `condition_alarm` event `lead_h` before it
//! (`value` = minutes to the failure); whether it is detected is drawn from
//! stream `"monitor"` when `recall` is below one. The scenario's
//! `maintenance_policy` (registry group `maintenance_policies`) answers the
//! alarm: ignore, maintain after the current job or PM, or maintain now (the
//! job resumes afterwards). A maintenance is a `predictive_maintenance` event
//! (`value` = minutes the averted failure was ahead) and state `PM` for
//! `maintenance_h`; it cancels the failure and draws a new time to failure
//! when it ends. A failure that comes first drops it. With
//! `false_alarms_per_week` a running tool (not down, not in PM) also raises
//! alarms without a failure coming, at exponential intervals (stream
//! `"false_alarm"`); they have no `value`, and a maintenance after one renews
//! the tool all the same.
//!
//! With `EquipmentType::scrap_on_failure` a failure while a job is processed
//! scraps it with that probability (one draw per such failure, stream
//! `"scrap"` per tool): each of its lots leaves the line with a `lot_scrap`
//! event, and the tool is empty after the repair. No lot replaces them; its
//! wafers do not count towards PMs.
//!
//! With `EquipmentType::major_failure` a failure is a major one with that
//! probability (one draw per failure of a tool at least `from_age_h` old,
//! stream `"major"` per tool, which its repair time comes from too): the
//! `failure` event then has the repair's hours as its `value`. The usual
//! repair time is drawn all the same, so the other failures keep theirs.
//!
//! The only output is a list of [`SimEvent`]; viewers, analytics and the
//! sensor model read that.
//!
//! The engine reproduces the Python reference event for event: the same heap
//! order (time, then insertion sequence), the same random draws in the same
//! order, and the same floating-point operations.
//!
//! A two-step line with one tool per group, run for a week:
//!
//! ```
//! use std::collections::BTreeMap;
//! use serde_json::json;
//! use wafertwin_core::{EquipmentType, EventKind, Layout, ProductSpec, Registry, Route, Scenario, ToolGroup, from_value};
//! use wafertwin_sim::SimInput;
//!
//! let products: Vec<ProductSpec> =
//!     vec![from_value(json!({"id": "P", "name": "P", "route_id": "R", "wafer_starts_per_month": 20000}))?];
//! let route: Route = from_value(json!({"id": "R", "steps": [
//!     {"id": "R-1", "name": "litho", "tool_group": "LITHO", "process_time_min": 40.0},
//!     {"id": "R-2", "name": "etch", "tool_group": "ETCH", "process_time_min": 30.0}]}))?;
//! let routes = BTreeMap::from([(route.id.clone(), route)]);
//! let mut groups = Vec::new();
//! let mut equipment = BTreeMap::new();
//! for g in ["LITHO", "ETCH"] {
//!     groups.push(from_value::<ToolGroup>(json!({"id": g, "equipment_type": g, "count": 1}))?);
//!     equipment.insert(g.to_string(), from_value::<EquipmentType>(json!({"id": g, "name": g, "footprint_m": [3.0, 2.0]}))?);
//! }
//! let layout = Layout::default(); // tools get default names, moves a fixed time
//! let scenario = Scenario::new("week").with(|s| {
//!     s.horizon_h = 24.0 * 7.0;
//!     s.transport_min = Some(5.0);
//! });
//! let mut registry = Registry::new();
//! wafertwin_sim::register(&mut registry); // dispatchers and maintenance policies
//! let input = SimInput::new(&products, &routes, &groups, &layout, &scenario, &equipment);
//! let events = wafertwin_sim::run(input, &registry)?;
//! let shipped = events.iter().filter(|e| e.kind == EventKind::LotShip).count();
//! assert!(shipped > 100, "{shipped}");
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

pub mod dispatch;
pub mod maintenance;

use std::cmp::{Ordering, Reverse};
use std::collections::{BTreeMap, BinaryHeap, HashMap, VecDeque};

use wafertwin_amhs::{HANDLING_MIN, shortest_path_edges, travel_path_m, travel_time_min};
use wafertwin_capacity::MINUTES_PER_MONTH;
use wafertwin_core::plugins::{
    AlarmContext, Dispatcher, MaintenanceAction, MaintenancePolicy, PluginError, QueueEntry,
};
use wafertwin_core::{
    AmhsGraph, BatchPolicy, ConditionMonitoring, EquipmentType, EventKind, Layout, Maintenance, Name, NodeKind,
    ProductSpec, RailBlocking, Recipe, Registry, ReleaseDist, Route, Scenario, SimEvent, Step, ToolGroup,
};
use wafertwin_equipment::{
    PyRandom, can_fail, sample_major_ttr_h, sample_residual_ttf_h, sample_ttf_h, sample_ttr_h, tool_rng,
};
use wafertwin_numeric::py_sum;

/// Location of a lot before its first move.
pub const START_BAY: &str = "__start__";

/// Everything a run needs.
#[derive(Debug, Clone, Copy)]
#[non_exhaustive]
pub struct SimInput<'a> {
    /// Products to release.
    pub products: &'a [ProductSpec],
    /// Routes by id.
    pub routes: &'a BTreeMap<String, Route>,
    /// Tool groups from the capacity plan.
    pub tool_groups: &'a [ToolGroup],
    /// Where tools stand; groups without placements get default tool names.
    pub layout: &'a Layout,
    /// Run settings.
    pub scenario: &'a Scenario,
    /// Rail network for transport times; `None` means a fixed minute per move.
    pub amhs: Option<&'a AmhsGraph>,
    /// Equipment types by id, for reliability.
    pub equipment: &'a BTreeMap<String, EquipmentType>,
    /// Recipes by id; a timed one (`Recipe::job_min`) sets the process time of the steps naming it.
    pub recipes: &'a BTreeMap<String, Recipe>,
}

static NO_RECIPES: BTreeMap<String, Recipe> = BTreeMap::new();

impl<'a> SimInput<'a> {
    /// A run of `products` on `tool_groups` without an AMHS graph (a fixed
    /// minute per move) and without recipes; set those with [`SimInput::with`].
    pub fn new(
        products: &'a [ProductSpec],
        routes: &'a BTreeMap<String, Route>,
        tool_groups: &'a [ToolGroup],
        layout: &'a Layout,
        scenario: &'a Scenario,
        equipment: &'a BTreeMap<String, EquipmentType>,
    ) -> Self {
        Self { products, routes, tool_groups, layout, scenario, amhs: None, equipment, recipes: &NO_RECIPES }
    }

    /// Returns the value after `f` changed it (the type is `#[non_exhaustive]`).
    #[must_use]
    pub fn with(mut self, f: impl FnOnce(&mut Self)) -> Self {
        f(&mut self);
        self
    }
}

/// Why a run cannot start.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum SimError {
    /// A product names a route that is not given.
    #[error("product {product:?} uses unknown route {route:?}")]
    UnknownRoute {
        /// The product.
        product: String,
        /// The missing route.
        route: String,
    },
    /// A route step runs on a tool group that is not in the plan.
    #[error("route {route:?} step {step:?} needs tool group {group:?}, which is not planned")]
    UnknownToolGroup {
        /// The route.
        route: String,
        /// The step.
        step: String,
        /// The missing group.
        group: String,
    },
    /// `EquipmentType::tools` names a tool the type does not have in the line.
    #[error(
        "equipment type {equipment_type:?} has a model of tool {tool:?}, which is not one of its tools in the line"
    )]
    UnknownTool {
        /// The equipment type.
        equipment_type: String,
        /// The missing tool.
        tool: String,
    },
    /// `Scenario::vehicle_contention` without an AMHS graph that has vehicles.
    #[error("vehicle contention needs an AMHS graph with at least one vehicle")]
    NoVehicles,
    /// `Scenario::bay_buffer` without a stocker in the AMHS graph.
    #[error("bay buffers need an AMHS graph with a stocker")]
    BufferWithoutStocker,
    /// `Scenario::rail_blocking` without `vehicle_contention`.
    #[error("rail blocking needs vehicle contention")]
    BlockingWithoutContention,
    /// Vehicles wait for each other in a circle and can never move again.
    #[error("rail deadlock at t = {t_min} min: vehicles {vehicles:?} wait for each other")]
    RailDeadlock {
        /// When it happened.
        t_min: f64,
        /// The vehicles that wait.
        vehicles: Vec<String>,
    },
    /// Tools blocked by full ports wait for full bays whose tools are
    /// blocked in turn (`BayBuffer::port_lots`): the line can never move again.
    #[error("port deadlock at t = {t_min} min: tool groups {groups:?} are blocked by lots for each other's full bays")]
    PortDeadlock {
        /// When it happened.
        t_min: f64,
        /// The tool groups whose tools are all blocked for good.
        groups: Vec<String>,
    },
    /// A tool's load port cannot be reached from its bay's port or back.
    #[error("no rail between {bay:?} and the load port {port:?}")]
    NoIntrabayPath {
        /// The bay's port.
        bay: String,
        /// The tool's load port.
        port: String,
    },
    /// `ReleaseControl::bottleneck` is not a tool group of the plan.
    #[error("release control bottleneck {group:?} is not a planned tool group")]
    UnknownBottleneck {
        /// The missing group.
        group: String,
    },
    /// A tool group's dispatcher failed (`Dispatcher::failed`); the run stopped.
    #[error("tool group {group:?}: dispatcher {rule:?} failed at t = {t_min} min")]
    DispatcherFailed {
        /// The tool group.
        group: String,
        /// Its dispatch rule.
        rule: String,
        /// When.
        t_min: f64,
    },
    /// The maintenance policy failed (`MaintenancePolicy::failed`); the run stopped.
    #[error("maintenance policy {policy:?} failed at t = {t_min} min")]
    PolicyFailed {
        /// The policy.
        policy: String,
        /// When.
        t_min: f64,
    },
    /// A tool group's dispatch rule or the scenario's maintenance policy is not registered.
    #[error(transparent)]
    Dispatcher(#[from] PluginError),
}

/// What a scheduled event does.
#[derive(Debug, Clone, Copy)]
enum Action {
    Release {
        product: usize,
        n: u64,
    },
    Arrive {
        lot: usize,
        group: usize,
    },
    BatchTimeout {
        group: usize,
    },
    Done {
        tool: usize,
        epoch: u64,
    },
    /// Ignored unless `life` is the tool's current one (a maintenance cancels it).
    Fail {
        tool: usize,
        life: u64,
    },
    /// A condition alarm ahead of the failure of the same `life`.
    Alarm {
        tool: usize,
        life: u64,
    },
    MaintEnd {
        tool: usize,
    },
    /// A condition alarm without a failure coming (`false_alarms_per_week`).
    FalseAlarm {
        tool: usize,
    },
    /// The policy is asked again about the alarm of `since` (`MaintenanceAction::Defer`);
    /// ignored unless `life` is the tool's current one.
    Reask {
        tool: usize,
        life: u64,
        since: f64,
    },
    /// A vehicle has driven `empty` minutes to the lot and loads it.
    Pickup {
        lot: usize,
        vehicle: usize,
        empty: f64,
    },
    /// A finished lot reaches the line's stocker and ships.
    Store {
        lot: usize,
    },
    /// A lot whose bay was full reaches a stocker (bay buffers).
    Park {
        lot: usize,
    },
    /// The stocker's crane has put a lot away (bay buffers with handling).
    Stored {
        lot: usize,
    },
    /// The stocker's crane has handed a lot out (bay buffers with handling).
    Retrieved {
        lot: usize,
        since: f64,
    },
    /// A vehicle has delivered its lot.
    VehicleFree {
        vehicle: usize,
    },
    /// A vehicle reached the end of its rail edge (rail blocking).
    Hop {
        vehicle: usize,
    },
    /// A vehicle done loading on the line lets the ones behind it go (ports on the line).
    Unhold {
        edge: usize,
    },
    /// A vehicle has loaded its lot on the line and sets off (ports on the line).
    Carry {
        vehicle: usize,
        lot: usize,
    },
    Repair {
        tool: usize,
    },
    /// The bottleneck's work went down: release the orders that fit.
    Open,
    PmDue {
        tool: usize,
        plan: usize,
    },
    /// The next stop for PMs (`Scenario::pm_window_h`).
    PmWindow,
    PmEnd {
        tool: usize,
    },
    /// A drift-based PM plan falls due, unless the tool was renewed since.
    DriftDue {
        tool: usize,
        plan: usize,
        renewal: u32,
    },
    /// A lot tracked in at a tool in another bay got to that bay
    /// (`Scenario::deliver_to_tool_bay`).
    Delivered {
        lot: usize,
    },
    /// An intrabay vehicle reached the end of its rail edge (`Scenario::intrabay_blocking`).
    IbHop {
        bay: usize,
        vehicle: usize,
    },
    /// An intrabay vehicle done loading on the rail lets the ones behind it go.
    IbUnhold {
        edge: usize,
    },
    /// An intrabay vehicle has loaded its lot on the rail and sets off.
    IbCarry {
        bay: usize,
        vehicle: usize,
    },
    /// A bay's own vehicle has taken a lot to (`inward`) or from a tool's load port.
    IntrabayDone {
        bay: usize,
        vehicle: usize,
        lot: usize,
        tool: usize,
        inward: bool,
    },
    SetupDone {
        tool: usize,
        epoch: u64,
    },
    /// A lot held by start control goes into its queue.
    Admit {
        lot: usize,
        group: usize,
        arrival_t: f64,
    },
}

/// A scheduled event; ordered like Python's `(t, seq, ...)` heap tuples.
#[derive(Debug)]
struct Pending {
    t: f64,
    seq: u64,
    action: Action,
}

impl PartialEq for Pending {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}
impl Eq for Pending {}
impl PartialOrd for Pending {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Pending {
    fn cmp(&self, other: &Self) -> Ordering {
        self.t.total_cmp(&other.t).then(self.seq.cmp(&other.seq))
    }
}

struct Lot {
    id: Name,
    route: usize,
    step: usize,
    /// Bay index; `None` before the first move.
    bay: Option<usize>,
    /// The tool it tracked out of, until its next move (intrabay rails).
    from_tool: Option<usize>,
    /// The tool in another bay it tracked in at, until it gets to that bay.
    to_tool: Option<usize>,
    release_t: f64,
    due_t: f64,
    wafers: u32,
    /// Queue order: super hot lots first, then by priority.
    rank: (bool, u32),
    /// Open critical queue times: (start step, end step, deadline).
    windows: Vec<(usize, usize, f64)>,
    /// Start controls the lot is counted in.
    gates: Vec<usize>,
    /// Tool of the last run of each step a later step is dedicated to: (step, tool).
    ran_on: Vec<(usize, usize)>,
    /// Process drift (ADR 0009): the tool with drift of the last run of each
    /// step: (step, tool).
    drifted_on: Vec<(usize, usize)>,
    /// The stocker (bay index) it is on its way to because its bay is full.
    park: Option<usize>,
    /// Its bay place is already counted (retrieved from a stocker).
    placed: bool,
    /// Waiting where it is for its full bay (`BayBuffer::hold_at_origin`).
    held: bool,
    /// The tool on whose port it waits (`BayBuffer::port_lots`).
    port: Option<usize>,
    /// The batching group it is due at (`BatchPolicy::LookAhead`).
    due_at: Option<usize>,
    /// The group whose waiting work it counts in, and its minutes there.
    work_at: Option<(usize, f64)>,
    /// Its bottleneck minutes counted in `bn_load` (workload release).
    bn_left: f64,
    /// The group where it holds a tool (super hot lots), counted in its `reserved`.
    reserved_at: Option<usize>,
    /// The free tool whose bay it is moving to (`Scenario::send_to_free_tool`).
    aim: Option<usize>,
    /// The tool it is bound to and its minutes counted in that tool's
    /// `bound_min` (`Scenario::pre_dispatch`), from its move's start to its track-in.
    bound: Option<(usize, f64)>,
}

/// Look-ahead batching: whether a batch of `waiting` lots (at most
/// `batch_size`) runs in fewer tool minutes per lot if it waits for lots due
/// at `etas`: `(eta - now + process_min) / lots` at some due lot's arrival
/// below `process_min / waiting` now.
fn waiting_pays(etas: &[f64], now: f64, waiting: usize, batch_size: usize, process_min: f64) -> bool {
    let mut etas = etas.to_vec();
    etas.sort_by(f64::total_cmp);
    let now_rate = process_min / waiting.max(1) as f64;
    etas.iter()
        .take(batch_size.saturating_sub(waiting))
        .enumerate()
        .any(|(k, &eta)| (eta.max(now) - now + process_min) / ((waiting + k + 1) as f64) < now_rate)
}

/// As [`waiting_pays`], weighing the lots' waiting too: waiting for the
/// k-th due lot costs its tool minutes plus `weight` x the minutes the
/// waiting lots and the k - 1 earlier arrivals wait for it, per lot.
fn waiting_pays_weighted(
    etas: &[f64],
    now: f64,
    waiting: usize,
    batch_size: usize,
    process_min: f64,
    weight: f64,
) -> bool {
    let mut etas: Vec<f64> = etas.iter().map(|&t| t.max(now)).collect();
    etas.sort_by(f64::total_cmp);
    let now_rate = process_min / waiting.max(1) as f64;
    let mut arrived = 0.0;
    for (k, &eta) in etas.iter().take(batch_size.saturating_sub(waiting)).enumerate() {
        let waited = waiting as f64 * (eta - now) + (k as f64 * eta - arrived);
        arrived += eta;
        if (eta - now + process_min + weight * waited) / ((waiting + k + 1) as f64) < now_rate {
            return true;
        }
    }
    false
}

/// Start control of a critical queue time (`QueueTimeLimit::max_lots`).
struct Gate {
    start: usize,
    end: usize,
    max_lots: usize,
    /// Lots counted: past the gate and still in the window.
    inside: usize,
    /// Lots waiting in front of the start step's queue: (lot, group, arrival time).
    held: Vec<(usize, usize, f64)>,
}

struct Group<'a> {
    tg: &'a ToolGroup,
    bay: usize,
    free: Vec<usize>,
    queue: Vec<QueueEntry>,
    /// Lot index of each queue entry.
    queue_lots: Vec<usize>,
    dispatcher: Box<dyn Dispatcher>,
    /// Super hot lots on their way here; each holds a free tool.
    reserved: usize,
    /// Whether any step run here names a setup state.
    has_setups: bool,
    /// Whether any step run here has LTL dedication.
    has_dedication: bool,
    /// Whether its dispatcher reads `QueueEntry::next_work_min`.
    wants_next_work: bool,
}

struct Job {
    batch: Vec<usize>,
    end: f64,
    /// When processing starts: after the setup, if there is one.
    prod_at: f64,
    /// Lots still on their way to the tool's bay (`deliver_to_tool_bay`);
    /// while any are, `end` and `prod_at` are unknown (infinite).
    waiting: usize,
    /// While waiting: the job's start, its setup and process minutes, and
    /// the end of a failure or maintenance meanwhile.
    start: f64,
    setup_min: f64,
    process_min: f64,
    paused_until: f64,
}

struct Tool<'a> {
    id: Name,
    group: usize,
    eq: Option<&'a EquipmentType>,
    rng: PyRandom,
    /// Bumps when a job is preempted; stale `Done` events are ignored.
    epoch: u64,
    job: Option<Job>,
    /// PM plans of the equipment type.
    pm: &'a [Maintenance],
    /// The plans each one covers (`Maintenance::covers`); empty when none does.
    covers: Vec<Vec<usize>>,
    /// Time-based plans that wait for one that covers them
    /// (`Maintenance::grace`): until when at the latest.
    held: Vec<Option<f64>>,
    /// Plans due and not started, oldest first.
    pm_due: VecDeque<usize>,
    in_pm: bool,
    /// A failure that fell during a PM; it starts when the PM ends.
    fail_after_pm: bool,
    /// Wafers processed since each plan's last PM (counter-based plans).
    wafers_since_pm: Vec<u64>,
    /// Wafers processed since the last stop for PMs (`Scenario::pm_window_h`).
    wafers_since_window: u64,
    /// Current setup state; `None` until the first setup.
    setup: Option<&'a str>,
    /// Draws random process times, made at the first one.
    process_rng: Option<PyRandom>,
    /// Draws random PM durations, made at the first one.
    pm_rng: Option<PyRandom>,
    /// Jobs left in the current setup campaign (`SetupChange::min_runs`).
    campaign_left: u32,
    /// Bumps whenever a failure is scheduled or cancelled; older `Fail`/`Alarm` actions are stale.
    life: u64,
    /// Time of the scheduled failure.
    fail_t: f64,
    /// A maintenance after a condition alarm waits for the current job or PM.
    maint_due: bool,
    /// A maintenance after a condition alarm waits for the next PM (`MaintenanceAction::WithPm`).
    maint_with_pm: bool,
    /// The running PM includes a maintenance: a new failure is drawn at its end.
    renew_at_pm_end: bool,
    /// The failure clock: virtual age in hours at `born_at` (minutes), the
    /// last renewal (imperfect maintenance, `Maintenance::restoration`).
    age0_h: f64,
    born_at: f64,
    /// When it was last renewed (repair, PM or predictive maintenance end):
    /// process drift counts from here (ADR 0009).
    renewed_at: f64,
    /// Renewals so far: a drift-based PM scheduled before the last one is void.
    renewals: u32,
    /// The policy asked to be asked again about an alarm (`MaintenanceAction::Defer`).
    deferred: bool,
    /// When each time-based PM plan is next due (infinite for counter-based plans).
    pm_next: Vec<f64>,
    /// Draws whether condition monitoring detects a failure, made at the first draw.
    monitor_rng: Option<PyRandom>,
    /// Draws the intervals between false alarms.
    false_alarm_rng: Option<PyRandom>,
    /// Draws whether a failure scraps the job, made at the first one.
    scrap_rng: Option<PyRandom>,
    /// Draws whether a failure is a major one, and its repair, made at the first one.
    major_rng: Option<PyRandom>,
    /// Broken down, from failure to repair.
    down: bool,
    /// Minutes from the bay's port to the tool's load port and back, handling
    /// included, when the AMHS graph has one (intrabay rails).
    intrabay: Option<(f64, f64)>,
    /// Minutes from its own bay's port to its load port, handling included
    /// (intrabay rails, a tool outside its group's bay).
    own_in: f64,
    /// Its own bay, when not its group's (a group standing in several bays):
    /// a lot it ran leaves from there.
    bay: Option<usize>,
    /// Lots from it waiting on its port for their full bay (`BayBuffer::port_lots`).
    on_port: u32,
    /// Its port is full: it takes no job until a lot leaves it (state BLOCKED).
    blocked: bool,
    /// Lots moving to its bay because it was free (`Scenario::send_to_free_tool`).
    aimed: u32,
    /// Lots bound to it (`Scenario::pre_dispatch`) and their process minutes.
    bound: Vec<usize>,
    bound_min: f64,
    /// Its load port's node on the intrabay rail.
    port_node: Option<Name>,
}

/// A bay's own vehicle on its intrabay rail (`Scenario::intrabay_vehicles`).
struct IbVehicle {
    id: Name,
    /// Rail node it stands at or is heading to.
    at: Name,
    busy: bool,
    /// With intrabay blocking: its index among all bays' vehicles, the ride
    /// it is on, its run along the rail (empty or `loaded`), the edge it is
    /// on, the edge it waits to enter (since when), since when it waits
    /// behind a vehicle loading on the rail, and the minutes it was blocked
    /// on this ride.
    flat: usize,
    leg: Option<IbLeg>,
    trip: Option<(Vec<usize>, usize, bool)>,
    on: Option<usize>,
    waits_for: Option<(usize, f64)>,
    stopped_since: Option<f64>,
    blocked: f64,
    /// Single track: the path index up to which its direction is reserved,
    /// and since when it waits for oncoming vehicles to clear the track.
    locked: usize,
    lock_since: Option<f64>,
}

/// A lot's ride between its bay's port and a tool's load port, waiting for
/// an intrabay vehicle since `since`.
#[derive(Clone, Copy)]
struct IbLeg {
    lot: usize,
    tool: usize,
    inward: bool,
    since: f64,
}

/// An AMHS vehicle (`Scenario::vehicle_contention`).
struct Vehicle {
    id: Name,
    /// Bay it stands at or is heading to; `None` at the line's start.
    at: Option<usize>,
    busy: bool,
    /// With rail blocking: the trip under way, the edge it is on, and the
    /// edge it waits to enter (since when).
    trip: Option<Trip>,
    on: Option<usize>,
    waits_for: Option<(usize, f64)>,
    /// Since when it waits behind a vehicle loading on the line (ports on the line).
    stopped_since: Option<f64>,
    /// Single track: the path index up to which its direction is reserved,
    /// and since when it waits for oncoming vehicles to clear the track.
    locked: usize,
    lock_since: Option<f64>,
}

/// A vehicle's run along rail edges (rail blocking).
struct Trip {
    path: Vec<usize>,
    /// Next edge of `path` to enter.
    next: usize,
    start_t: f64,
    end: TripEnd,
}

enum TripEnd {
    /// Driving empty to fetch the lot.
    Fetch(usize),
    /// Carrying the lot.
    Deliver(usize),
}

/// Rail edges, their capacity and who is on them (rail blocking).
struct RailState {
    port: HashMap<String, usize>,
    /// Minutes to drive each edge.
    minutes: Vec<f64>,
    cap: Vec<usize>,
    occ: Vec<usize>,
    waiting: Vec<VecDeque<usize>>,
    paths: HashMap<(usize, usize), Vec<usize>>,
    /// Ports on the main line (`RailBlocking::ports_on_line`).
    on_line: bool,
    /// Per edge: vehicles loading at its end (none may leave the edge), and
    /// the vehicles waiting at its end for them, in order.
    held: Vec<u32>,
    stopped: Vec<VecDeque<usize>>,
    /// Per edge: the node it ends at; per node: whether it ends a spur
    /// (every edge out of it goes back where the edge in came from).
    edge_dst: Vec<usize>,
    spur_end: Vec<bool>,
    /// Single track (`RailBlocking::single_track`): per edge its reverse,
    /// if there is one (both are one track), the vehicles that reserved it
    /// for their direction, and the vehicles waiting for oncoming ones to
    /// clear a track, in order.
    twin: Vec<Option<usize>>,
    lock: Vec<u32>,
    lock_waiters: Vec<usize>,
    /// Lanes per edge (`AmhsEdge::lanes`, else `RailBlocking::lanes`): a
    /// held edge stops the vehicles behind only while all of them are held.
    lanes: Vec<u32>,
}

impl RailState {
    /// The graph's edges with their capacities at the spacing, no vehicle on them.
    fn new(amhs: &AmhsGraph, blocking: &RailBlocking) -> Self {
        let per_min = amhs.vehicle_speed_m_s * 60.0;
        let index: HashMap<&str, usize> = amhs.nodes.iter().enumerate().map(|(i, n)| (n.id.as_str(), i)).collect();
        let edge_dst: Vec<usize> = amhs.edges.iter().map(|e| index.get(e.dst.as_str()).copied().unwrap_or(0)).collect();
        let spur_end = amhs
            .nodes
            .iter()
            .map(|n| {
                let mut out = amhs.edges.iter().filter(|e| e.src == n.id).map(|e| &e.dst);
                let first = out.next();
                first.is_some_and(|f| out.all(|d| d == f) && amhs.edges.iter().all(|e| e.dst != n.id || e.src == *f))
            })
            .collect();
        RailState {
            on_line: blocking.ports_on_line,
            held: vec![0; amhs.edges.len()],
            stopped: vec![VecDeque::new(); amhs.edges.len()],
            edge_dst,
            spur_end,
            port: amhs.nodes.iter().enumerate().map(|(i, n)| (n.id.clone(), i)).collect(),
            minutes: amhs.edges.iter().map(|e| e.travel_m(amhs.vehicle_speed_m_s) / per_min).collect(),
            cap: amhs
                .edges
                .iter()
                .map(|e| {
                    ((e.length_m / blocking.spacing_m).floor() as usize).max(1)
                        * e.lanes.unwrap_or(blocking.lanes).max(1) as usize
                })
                .collect(),
            lanes: amhs.edges.iter().map(|e| e.lanes.unwrap_or(blocking.lanes).max(1)).collect(),
            occ: vec![0; amhs.edges.len()],
            waiting: vec![VecDeque::new(); amhs.edges.len()],
            paths: HashMap::new(),
            twin: if blocking.single_track {
                let index: HashMap<(&str, &str), usize> =
                    amhs.edges.iter().enumerate().map(|(k, e)| ((e.src.as_str(), e.dst.as_str()), k)).collect();
                amhs.edges
                    .iter()
                    .map(|e| index.get(&(e.dst.as_str(), e.src.as_str())).copied().filter(|_| e.src != e.dst))
                    .collect()
            } else {
                vec![None; amhs.edges.len()]
            },
            lock: vec![0; amhs.edges.len()],
            lock_waiters: Vec::new(),
        }
    }

    /// Single track: a vehicle about to enter `path[i]` reserves the run of
    /// two-way edges from there for its direction, unless an oncoming
    /// vehicle holds one of them; returns where the run ends (`i` itself
    /// when `path[i]` is one-way or already reserved, i.e. `i < locked`).
    fn reserve(&mut self, path: &[usize], i: usize, locked: usize) -> Option<usize> {
        if i < locked || self.twin[path[i]].is_none() {
            return Some(locked);
        }
        let mut j = i;
        while j < path.len() && self.twin[path[j]].is_some() {
            j += 1;
        }
        if path[i..j].iter().any(|&e| self.twin[e].is_some_and(|r| self.lock[r] > 0)) {
            return None;
        }
        for &e in &path[i..j] {
            self.lock[e] += 1;
        }
        Some(j)
    }

    /// Single track: a vehicle left `edge`; true when that frees the track
    /// for oncoming vehicles.
    fn release(&mut self, edge: usize) -> bool {
        if self.twin[edge].is_none() {
            return false;
        }
        self.lock[edge] -= 1;
        self.lock[edge] == 0
    }

    /// Ports on the line: holds the edge nobody may leave while a vehicle
    /// loads at the end of `path` (the edge into the spur's junction when
    /// the port ends a spur, else the edge into the port).
    fn hold_edge(&mut self, path: &[usize]) -> Option<usize> {
        let &last = path.last()?;
        let edge = if self.spur_end[self.edge_dst[last]] && path.len() >= 2 { path[path.len() - 2] } else { last };
        self.held[edge] += 1;
        Some(edge)
    }

    /// Edges from node `from` to node `to` on the shortest path (cached;
    /// none when either is not a node, they are equal or no path joins them).
    fn path(&mut self, amhs: &AmhsGraph, from: &str, to: &str) -> Vec<usize> {
        match (self.port.get(from), self.port.get(to)) {
            (Some(&a), Some(&b)) if a != b => self
                .paths
                .entry((a, b))
                .or_insert_with(|| shortest_path_edges(amhs, &amhs.nodes[a].id, &amhs.nodes[b].id).unwrap_or_default())
                .clone(),
            _ => Vec::new(),
        }
    }
}

/// CPython's `random.uniform(mean - offset, mean + offset)`.
fn uniform(rng: &mut PyRandom, mean: f64, offset: f64) -> f64 {
    let (a, b) = (mean - offset, mean + offset);
    a + (b - a) * rng.random()
}

struct Sim<'a> {
    input: SimInput<'a>,
    routes: Vec<&'a Route>,
    /// Route index of each product.
    product_route: Vec<usize>,
    /// Group index of each step of each route.
    step_groups: Vec<Vec<usize>>,
    /// Process time of each step and all later ones, per route (`[0]` is the raw process time).
    remaining: Vec<Vec<f64>>,
    bays: Vec<Name>,
    /// Shared texts of the events: `START_BAY`, the steps' ids (per route
    /// and step) and the tool states.
    start: Name,
    step_names: Vec<Vec<Name>>,
    states: HashMap<&'static str, Name>,
    groups: Vec<Group<'a>>,
    tools: Vec<Tool<'a>>,
    lots: Vec<Lot>,
    travel: HashMap<(usize, usize), f64>,
    heap: BinaryHeap<Reverse<Pending>>,
    seq: u64,
    events: Vec<SimEvent>,
    /// Decides which lots run sampled steps.
    sampling: PyRandom,
    /// Draws random transport times (`Scenario::transport_offset_min`, with a fixed `transport_min`).
    transport: Option<PyRandom>,
    /// Decides which lots are reworked.
    rework: PyRandom,
    /// Per route and step: the step a reworked lot goes back to, with the probability.
    rework_to: Vec<Vec<Option<(usize, f64)>>>,
    /// Per route and step: the end step and minutes of its critical queue time.
    queue_limit: Vec<Vec<Option<(usize, f64)>>>,
    /// Per route and step: the start control of the step's critical queue time.
    gate_at: Vec<Vec<Option<usize>>>,
    gates: Vec<Gate>,
    /// Per route and step: the earlier step whose tool it must run on (LTL dedication).
    dedicated: Vec<Vec<Option<usize>>>,
    /// Per route and step: whether a later step is dedicated to it.
    referenced: Vec<Vec<bool>>,
    /// Answers condition alarms (`Scenario::maintenance_policy`).
    policy: Option<Box<dyn MaintenancePolicy>>,
    /// AMHS vehicles, with vehicle contention.
    vehicles: Vec<Vehicle>,
    /// Lots waiting for a vehicle, in request order.
    requests: Vec<usize>,
    /// The vehicle carrying each lot on its way.
    carrying: HashMap<usize, usize>,
    /// Empty-run minutes between bays.
    empty: HashMap<(usize, usize), f64>,
    /// The line's stocker (as a bay): lots start and ship there.
    stocker: Option<usize>,
    /// Bay buffers: per bay the lots it holds (`None`: no buffers), the lots
    /// counted there, the stockers nearest first, and the lots stored for it
    /// (lot, time stored); per stocker (as a bay) the lots counted there and
    /// when its crane is free; the stockers' room and handling minutes.
    buffer: Option<Vec<usize>>,
    bay_lots: Vec<usize>,
    park_at: Vec<Vec<(usize, f64)>>,
    parked: Vec<Vec<(usize, f64)>>,
    stocker_lots: Vec<usize>,
    crane_free: Vec<Vec<f64>>,
    stocker_room: usize,
    handling: f64,
    hold_at_origin: bool,
    /// Lots a tool's port holds while they wait there (0: no limit).
    port_lots: u32,
    /// `BatchPolicy::LookAhead`: per group whether it batches, and the lots
    /// due there with their expected arrival.
    /// WINQ: whether any group needs the work waiting at others, each
    /// group's tools, and per group the process minutes of the lots queued
    /// there or on their way.
    track_work: bool,
    members: Vec<Vec<usize>>,
    /// Release control: whether it is on, the most lots in the line
    /// (CONWIP), the lots in it, and the orders waiting (product, lot
    /// number, planned release); workload release: the cap on the
    /// bottleneck's work not yet started (minutes, all its tools), that
    /// work, and per route and step the bottleneck minutes per lot from
    /// that step on (one more entry: 0).
    control: bool,
    /// Super hot lots hold a tool at their next step from track-in on
    /// (`Scenario::reserve_ahead`).
    reserve_ahead: bool,
    /// Lots for a tool in another bay ride on there after track-in
    /// (`Scenario::deliver_to_tool_bay`).
    to_tool_bay: bool,
    /// Lots go to the bay of a free tool (`Scenario::send_to_free_tool`).
    to_free_tool: bool,
    /// Lots are bound to a tool at their move's start (`Scenario::pre_dispatch`).
    pre_dispatch: bool,
    /// Each bay's own vehicles (`Scenario::intrabay_vehicles`; empty: none).
    ib: Vec<Vec<IbVehicle>>,
    /// Per bay the legs waiting for one of them, first come first served.
    ib_queue: Vec<VecDeque<IbLeg>>,
    /// Minutes an intrabay vehicle drives empty between two rail nodes.
    ib_empty: HashMap<(Name, Name), f64>,
    /// Intrabay blocking: edges and their occupancy by intrabay vehicles,
    /// and each of those as (bay, vehicle) by its `flat` index.
    ib_rail: Option<RailState>,
    ib_flat: Vec<(usize, usize)>,
    wip_cap: Option<usize>,
    in_line: usize,
    orders: VecDeque<(usize, u64, f64)>,
    bn_cap: Option<f64>,
    bn_load: f64,
    bn_after: Vec<Vec<f64>>,
    work: Vec<f64>,
    look_ahead: bool,
    batching: Vec<bool>,
    due: Vec<HashMap<usize, f64>>,
    /// Per group the release times of lots whose first step it runs
    /// (sorted), the first not yet passed, and the move minutes from the
    /// release point.
    releases: Vec<Vec<f64>>,
    released: Vec<usize>,
    release_min: Vec<f64>,
    /// `Scenario::look_ahead_steps`; above 1 lots further back are due
    /// (forecasts, dropped once past) and releases are kept per group with
    /// their minutes to it (`ahead_releases`, sorted by release time).
    ahead_steps: usize,
    ahead_releases: Vec<Vec<(f64, f64)>>,
    /// `Scenario::batch_wait_weight`.
    wait_weight: f64,
    /// Rail blocking: edges and their occupancy.
    rail: Option<RailState>,
    /// Minutes each lot's vehicle was blocked on its way (rail blocking).
    blocked: HashMap<usize, f64>,
    /// Set when the run must stop: vehicles deadlocked or a dispatcher failed.
    halt: Option<SimError>,
}

/// Vehicles that can never move again: each waits to enter an edge (`waits`)
/// whose vehicles (`on`) all wait in turn for such edges. An edge with a
/// moving vehicle on it frees up, and so does the chain behind it.
fn stuck_vehicles(on: &[Option<usize>], waits: &[Option<usize>]) -> Vec<usize> {
    let mut stuck: Vec<bool> = waits.iter().map(Option::is_some).collect();
    loop {
        let mut changed = false;
        for v in 0..waits.len() {
            let Some(edge) = waits[v].filter(|_| stuck[v]) else { continue };
            if (0..on.len()).any(|o| on[o] == Some(edge) && !stuck[o]) {
                stuck[v] = false;
                changed = true;
            }
        }
        if !changed {
            return (0..stuck.len()).filter(|&v| stuck[v]).collect();
        }
    }
}

/// The tool a lot must run its current step on (LTL dedication), if any.
fn dedicated_tool(lots: &[Lot], dedicated: &[Vec<Option<usize>>], lot: usize) -> Option<usize> {
    let l = &lots[lot];
    if let Some((t, _)) = l.bound {
        return Some(t);
    }
    let at = dedicated[l.route][l.step]?;
    l.ran_on.iter().find(|r| r.0 == at).map(|r| r.1)
}

/// Registers the built-in dispatchers and maintenance policies.
pub fn register(registry: &mut Registry) {
    dispatch::register(registry);
    maintenance::register(registry);
}

/// Runs the scenario and returns its events in time order.
pub fn run(input: SimInput<'_>, registry: &Registry) -> Result<Vec<SimEvent>, SimError> {
    let own = own_models(&input);
    let mut sim = Sim::new(input, &own, registry)?;
    sim.run(&mut |_| {});
    match sim.halt {
        Some(e) => Err(e),
        None => Ok(sim.events),
    }
}

/// Events [`run_with`] hands its sink at a time (at least; the last batch
/// may be smaller).
pub const STREAM_CHUNK: usize = 1 << 16;

/// Runs the scenario and streams its events in time order: `sink` gets
/// batches of at least [`STREAM_CHUNK`] events (the last one smaller) and
/// must take them out of the vector (`drain(..)`, `std::mem::take`). The
/// same events as [`run`], without holding them all. On an error the
/// events up to it have been handed over.
pub fn run_with(
    input: SimInput<'_>,
    registry: &Registry,
    sink: &mut dyn FnMut(&mut Vec<SimEvent>),
) -> Result<(), SimError> {
    let own = own_models(&input);
    let mut sim = Sim::new(input, &own, registry)?;
    sim.run(sink);
    if !sim.events.is_empty() {
        sink(&mut sim.events);
    }
    match sim.halt {
        Some(e) => Err(e),
        None => Ok(()),
    }
}

/// The equipment of the tools with a model of their own, by type and tool id.
type OwnModels = BTreeMap<String, BTreeMap<String, EquipmentType>>;

fn own_models(input: &SimInput<'_>) -> OwnModels {
    let own = input.equipment.iter().filter(|(_, eq)| !eq.tools.is_empty());
    own.map(|(id, eq)| (id.clone(), eq.tools.keys().map(|t| (t.clone(), eq.of_tool(t))).collect())).collect()
}

/// Each product's flow allowance in minutes: a lot released at `t` is due at
/// `t + allowance`, with `due_flow_factor` x the route's raw process time
/// summed as the simulator does. Products with an unknown route are left out.
pub fn due_allowances(products: &[ProductSpec], routes: &BTreeMap<String, Route>) -> BTreeMap<String, f64> {
    products
        .iter()
        .filter_map(|p| {
            let route = routes.get(&p.route_id)?;
            Some((p.id.clone(), p.due_flow_factor * py_sum(route.steps.iter().map(|s| s.expected_min()))))
        })
        .collect()
}

pub use wafertwin_core::product_of_lot;

/// Setup minutes `step` needs on a tool of type `eq` in setup state `current`
/// (the type's setup matrix first, else `Step::setup_min`); `None` when it
/// needs no setup.
fn setup_need(step: &Step, current: Option<&str>, eq: Option<&EquipmentType>) -> Option<f64> {
    let want = step.setup.as_deref()?;
    (step.setup_always || current != Some(want))
        .then(|| eq.map_or(step.setup_min, |e| e.setup_min(current, want, step.setup_min)))
}

fn event(t: f64, kind: EventKind) -> SimEvent {
    SimEvent::new(t, kind)
}

impl<'a> Sim<'a> {
    fn new(input: SimInput<'a>, own: &'a OwnModels, registry: &Registry) -> Result<Self, SimError> {
        let group_index: HashMap<&str, usize> =
            input.tool_groups.iter().enumerate().map(|(i, tg)| (tg.id.as_str(), i)).collect();

        // Routes used by products, with each step's group resolved up front.
        let mut route_index: HashMap<&str, usize> = HashMap::new();
        let (mut routes, mut step_groups, mut product_route) = (Vec::new(), Vec::new(), Vec::new());
        for p in input.products {
            let route = input
                .routes
                .get(&p.route_id)
                .ok_or_else(|| SimError::UnknownRoute { product: p.id.clone(), route: p.route_id.clone() })?;
            if let Some(&ri) = route_index.get(route.id.as_str()) {
                product_route.push(ri);
                continue;
            }
            let groups = route
                .steps
                .iter()
                .map(|s| {
                    group_index.get(s.tool_group.as_str()).copied().ok_or_else(|| SimError::UnknownToolGroup {
                        route: route.id.clone(),
                        step: s.id.clone(),
                        group: s.tool_group.clone(),
                    })
                })
                .collect::<Result<Vec<_>, _>>()?;
            route_index.insert(&route.id, routes.len());
            product_route.push(routes.len());
            routes.push(route);
            step_groups.push(groups);
        }

        // Tools and bays from the placements (the last placement's bay wins, as in Python).
        let mut tools_by_group: HashMap<&str, Vec<&str>> = HashMap::new();
        let mut bay_by_group: HashMap<&str, &str> = HashMap::new();
        let bay_of_tool: HashMap<&str, &str> =
            input.layout.placements.iter().map(|p| (p.tool_id.as_str(), p.bay.as_str())).collect();
        for p in &input.layout.placements {
            tools_by_group.entry(&p.tool_group).or_default().push(&p.tool_id);
            bay_by_group.insert(&p.tool_group, &p.bay);
        }

        let index_of = |r: &Route, id: &str| r.steps.iter().position(|s| s.id == id);
        // process drift (ADR 0009) reworks in loops without a base probability too
        let any_drift = input.equipment.values().any(|e| e.drift.is_some());
        let rework_to = routes
            .iter()
            .map(|r| {
                r.steps
                    .iter()
                    .enumerate()
                    .map(|(k, s)| {
                        let to = index_of(r, s.rework_to.as_deref()?).filter(|&j| j <= k)?;
                        // with process drift a loop without a base probability reworks too
                        (s.rework_probability > 0.0 || any_drift).then_some((to, s.rework_probability))
                    })
                    .collect()
            })
            .collect();
        let queue_limit = routes
            .iter()
            .map(|r| {
                r.steps
                    .iter()
                    .enumerate()
                    .map(|(k, s)| {
                        let q = s.queue_time_limit.as_ref()?;
                        Some((index_of(r, &q.to_step).filter(|&j| j > k)?, q.max_min))
                    })
                    .collect()
            })
            .collect();
        let mut gates = Vec::new();
        let gate_at = routes
            .iter()
            .zip(&queue_limit)
            .map(|(r, limits): (&&Route, &Vec<Option<(usize, f64)>>)| {
                r.steps
                    .iter()
                    .zip(limits)
                    .enumerate()
                    .map(|(start, (s, limit))| {
                        let max_lots = s.queue_time_limit.as_ref()?.max_lots?;
                        let (end, _) = (*limit)?;
                        let max_lots = max_lots as usize;
                        gates.push(Gate { start, end, max_lots, inside: 0, held: Vec::new() });
                        Some(gates.len() - 1)
                    })
                    .collect()
            })
            .collect();
        let dedicated: Vec<Vec<Option<usize>>> = routes
            .iter()
            .map(|r| {
                r.steps
                    .iter()
                    .enumerate()
                    .map(|(k, s)| index_of(r, s.dedicated_to.as_deref()?).filter(|&j| j < k))
                    .collect()
            })
            .collect();
        let referenced = dedicated.iter().map(|d| (0..d.len()).map(|k| d.contains(&Some(k))).collect()).collect();
        let policy = match input.scenario.maintenance_policy.as_deref() {
            Some(name) => Some(registry.maintenance_policies.get(name)?),
            None => None,
        };
        let mut sim = Sim {
            input,
            policy,
            vehicles: Vec::new(),
            requests: Vec::new(),
            carrying: HashMap::new(),
            empty: HashMap::new(),
            stocker: None,
            buffer: None,
            bay_lots: Vec::new(),
            park_at: Vec::new(),
            parked: Vec::new(),
            stocker_lots: Vec::new(),
            crane_free: Vec::new(),
            stocker_room: usize::MAX,
            handling: 0.0,
            hold_at_origin: false,
            port_lots: 0,
            track_work: false,
            members: Vec::new(),
            control: input.scenario.release_control.is_some(),
            reserve_ahead: input.scenario.reserve_ahead,
            to_tool_bay: input.scenario.deliver_to_tool_bay,
            to_free_tool: input.scenario.send_to_free_tool,
            pre_dispatch: input.scenario.pre_dispatch,
            ib: Vec::new(),
            ib_queue: Vec::new(),
            ib_empty: HashMap::new(),
            ib_rail: None,
            ib_flat: Vec::new(),
            wip_cap: input.scenario.release_control.as_ref().and_then(|r| r.wip_lots).map(|n| n.max(1) as usize),
            in_line: 0,
            orders: VecDeque::new(),
            bn_cap: None,
            bn_load: 0.0,
            bn_after: Vec::new(),
            work: Vec::new(),
            look_ahead: false,
            batching: Vec::new(),
            due: Vec::new(),
            releases: Vec::new(),
            released: Vec::new(),
            release_min: Vec::new(),
            ahead_steps: input.scenario.look_ahead_steps.max(1) as usize,
            ahead_releases: Vec::new(),
            wait_weight: input.scenario.batch_wait_weight,
            rail: None,
            blocked: HashMap::new(),
            halt: None,
            dedicated,
            referenced,
            rework_to,
            queue_limit,
            gate_at,
            gates,
            rework: tool_rng(input.scenario.seed, "lots", "rework"),
            remaining: routes
                .iter()
                .map(|r| (0..r.steps.len()).map(|i| py_sum(r.steps[i..].iter().map(|s| s.expected_min()))).collect())
                .collect(),
            routes,
            product_route,
            step_groups,
            bays: Vec::new(),
            start: START_BAY.into(),
            step_names: Vec::new(),
            states: HashMap::new(),
            groups: Vec::new(),
            tools: Vec::new(),
            lots: Vec::new(),
            travel: HashMap::new(),
            heap: BinaryHeap::new(),
            seq: 0,
            events: Vec::new(),
            sampling: tool_rng(input.scenario.seed, "lots", "sampling"),
            transport: (input.scenario.transport_min.is_some() && input.scenario.transport_offset_min > 0.0)
                .then(|| tool_rng(input.scenario.seed, "lots", "transport")),
        };
        let seed = input.scenario.seed;
        let mut group_tools: Vec<Vec<usize>> = Vec::new();
        let mut elsewhere: Vec<(usize, &str)> = Vec::new(); // tools outside their group's bay
        for (gi, tg) in input.tool_groups.iter().enumerate() {
            let bay_name = bay_by_group.get(tg.id.as_str()).map_or_else(|| format!("bay-{}", tg.id), |b| b.to_string());
            let bay = match sim.bays.iter().position(|b| **b == *bay_name) {
                Some(i) => i,
                None => {
                    sim.bays.push(bay_name.as_str().into());
                    sim.bays.len() - 1
                }
            };
            let names: Vec<String> = match tools_by_group.get(tg.id.as_str()) {
                Some(t) => t.iter().map(|s| s.to_string()).collect(),
                None => (1..=tg.count).map(|k| format!("{}-{k:02}", tg.id)).collect(),
            };
            let eq_of_type = input.equipment.get(&tg.equipment_type);
            let own_of_type = own.get(&tg.equipment_type);
            let mut ids = Vec::new();
            for name in names {
                let eq = own_of_type.and_then(|o| o.get(&name)).or(eq_of_type);
                if let Some(&b) = bay_of_tool.get(name.as_str()).filter(|b| ***b != *bay_name) {
                    elsewhere.push((sim.tools.len(), b));
                }
                ids.push(sim.tools.len());
                let rng = tool_rng(seed, &name, "reliability");
                let pm = eq.map_or(&[][..], |e| e.pm.as_slice());
                sim.tools.push(Tool {
                    id: name.into(),
                    group: gi,
                    eq,
                    rng,
                    epoch: 0,
                    job: None,
                    pm,
                    covers: match eq {
                        Some(e) if pm.iter().any(|m| !m.covers.is_empty()) => {
                            (0..pm.len()).map(|p| e.covered_pms(p)).collect()
                        }
                        _ => Vec::new(),
                    },
                    held: vec![None; pm.len()],
                    pm_due: VecDeque::new(),
                    in_pm: false,
                    fail_after_pm: false,
                    wafers_since_pm: vec![0; pm.len()],
                    wafers_since_window: 0,
                    setup: None,
                    process_rng: None,
                    pm_rng: None,
                    campaign_left: 0,
                    life: 0,
                    fail_t: f64::INFINITY,
                    maint_due: false,
                    maint_with_pm: false,
                    renew_at_pm_end: false,
                    age0_h: 0.0,
                    born_at: 0.0,
                    renewed_at: 0.0,
                    renewals: 0,
                    deferred: false,
                    pm_next: vec![f64::INFINITY; pm.len()],
                    monitor_rng: None,
                    false_alarm_rng: None,
                    scrap_rng: None,
                    major_rng: None,
                    down: false,
                    intrabay: None,
                    own_in: 0.0,
                    bay: None,
                    on_port: 0,
                    blocked: false,
                    aimed: 0,
                    bound: Vec::new(),
                    bound_min: 0.0,
                    port_node: None,
                });
            }
            let dispatcher = registry.dispatchers.get(&tg.dispatch_rule)?;
            sim.groups.push(Group {
                tg,
                bay,
                free: Vec::new(),
                queue: Vec::new(),
                queue_lots: Vec::new(),
                dispatcher,
                reserved: 0,
                has_setups: sim
                    .routes
                    .iter()
                    .any(|r| r.steps.iter().any(|s| s.tool_group == tg.id && s.setup.is_some())),
                has_dedication: sim
                    .routes
                    .iter()
                    .any(|r| r.steps.iter().any(|s| s.tool_group == tg.id && s.dedicated_to.is_some())),
                wants_next_work: false,
            });
            let g = sim.groups.last_mut().expect("just pushed");
            g.wants_next_work = g.dispatcher.needs_next_work();
            sim.track_work |= g.wants_next_work;
            sim.members.push(ids.clone());
            group_tools.push(ids);
        }
        for (id, models) in own {
            let of_type = || (sim.groups.iter().zip(&sim.members)).filter(|(g, _)| g.tg.equipment_type == *id);
            let has = |tool: &str| of_type().any(|(_, m)| m.iter().any(|&t| *sim.tools[t].id == *tool));
            // a type that is not in the line runs nowhere, nor do its tools
            if let Some(tool) = models.keys().find(|t| of_type().next().is_some() && !has(t)) {
                return Err(SimError::UnknownTool { equipment_type: id.clone(), tool: tool.clone() });
            }
        }
        // after the groups' bays, so a group in one bay keeps its index
        for (t, name) in elsewhere {
            let b = sim.bays.iter().position(|b| **b == *name).unwrap_or_else(|| {
                sim.bays.push(name.into());
                sim.bays.len() - 1
            });
            sim.tools[t].bay = Some(b);
        }
        if sim.pre_dispatch {
            for (g, members) in sim.members.iter().enumerate() {
                if members.iter().any(|&t| sim.tools[t].bay.is_some()) {
                    sim.groups[g].has_dedication = true;
                }
            }
        }

        sim.work = vec![0.0; sim.groups.len()];
        sim.step_names = sim.routes.iter().map(|r| r.steps.iter().map(|s| s.id.as_str().into()).collect()).collect();

        // Workload release: the bottleneck and the work ahead of each step.
        if let Some(rc) = &input.scenario.release_control
            && let Some(h) = rc.bottleneck_h
        {
            let g = match &rc.bottleneck {
                Some(id) => (sim.groups.iter().position(|g| g.tg.id == *id))
                    .ok_or_else(|| SimError::UnknownBottleneck { group: id.clone() })?,
                None => bottleneck(&sim, input.products),
            };
            sim.bn_cap = Some(h * 60.0 * sim.members[g].len().max(1) as f64);
            sim.bn_after = (sim.routes.iter().zip(&sim.step_groups))
                .map(|(r, groups)| {
                    let mut after = vec![0.0; r.steps.len() + 1];
                    for k in (0..r.steps.len()).rev() {
                        let s = &r.steps[k];
                        let own =
                            if groups[k] == g { s.expected_min() / f64::from(s.batch_size_lots.max(1)) } else { 0.0 };
                        after[k] = after[k + 1] + own;
                    }
                    after
                })
                .collect();
        }

        // Initial state and first failures, in Python's order.
        let stagger = input.scenario.pm_stagger;
        for (gi, ids) in group_tools.into_iter().enumerate() {
            sim.groups[gi].free = ids.clone();
            let n = ids.len() as f64;
            for (k, tool) in ids.into_iter().enumerate() {
                // the share of each PM interval behind the tool (Scenario::pm_stagger)
                let done = if stagger { k as f64 / n } else { 0.0 };
                let mut e = event(0.0, EventKind::ToolState);
                e.tool_id = Some(sim.tools[tool].id.clone());
                e.state = Some("IDLE".into());
                sim.events.push(e);
                if input.scenario.failures && can_fail(sim.tools[tool].eq) {
                    let t = sim.sample_ttf_min(tool);
                    sim.schedule_failure(tool, 0.0, t);
                    sim.schedule_false_alarm(tool, 0.0);
                }
                for (plan, m) in sim.tools[tool].pm.iter().enumerate() {
                    if let Some(every) = m.every_h {
                        let mut h = m.first_h.unwrap_or(every);
                        if done > 0.0 {
                            h -= every * done;
                            if h <= 0.0 {
                                h += every;
                            }
                        }
                        let t = h * 60.0;
                        sim.tools[tool].pm_next[plan] = t;
                        if input.scenario.pm_window_h.is_none() {
                            sim.at(t, Action::PmDue { tool, plan });
                        }
                    }
                    if let Some(every) = m.every_wafers {
                        sim.tools[tool].wafers_since_pm[plan] = (f64::from(every) * done).floor() as u64;
                    }
                }
                sim.schedule_drift_pm(tool, 0.0);
            }
        }
        if let Some(h) = input.scenario.pm_window_h {
            sim.at(h * 60.0, Action::PmWindow);
        }

        // The line's stocker: the AMHS graph's first stocker port.
        if let Some(name) = input
            .amhs
            .and_then(|a| a.nodes.iter().find(|n| n.kind == NodeKind::Stocker).and_then(|n| n.id.strip_prefix("port-")))
        {
            let idx = sim.bays.iter().position(|b| **b == *name).unwrap_or_else(|| {
                sim.bays.push(name.into());
                sim.bays.len() - 1
            });
            sim.stocker = Some(idx);
        }

        // Bay buffers: every stocker port, and the one nearest to each bay.
        if let Some(b) = &input.scenario.bay_buffer {
            if input.amhs.is_none() && !b.hold_at_origin {
                return Err(SimError::BufferWithoutStocker);
            }
            let nodes = input.amhs.map_or(&[][..], |a| &a.nodes[..]);
            let mut stockers = Vec::new();
            for n in nodes.iter().filter(|n| n.kind == NodeKind::Stocker && !b.hold_at_origin) {
                let Some(name) = n.id.strip_prefix("port-") else { continue };
                let idx = sim.bays.iter().position(|b| **b == *name).unwrap_or_else(|| {
                    sim.bays.push(name.into());
                    sim.bays.len() - 1
                });
                stockers.push(idx);
            }
            if stockers.is_empty() && !b.hold_at_origin {
                return Err(SimError::BufferWithoutStocker);
            }
            sim.hold_at_origin = b.hold_at_origin;
            sim.port_lots = b.port_lots;
            let port = |b: usize| format!("port-{}", sim.bays[b]);
            sim.park_at = (0..sim.bays.len())
                .map(|bay| {
                    let Some(amhs) = input.amhs.filter(|_| !stockers.is_empty()) else { return Vec::new() };
                    let mut near: Vec<(f64, usize)> = stockers
                        .iter()
                        .map(|&s| (travel_path_m(amhs, &port(s), &port(bay)), s))
                        .filter(|&(d, s)| d.is_finite() && s != bay)
                        .collect();
                    // stable: the first of equally near stockers first
                    near.sort_by(|a, b| a.0.total_cmp(&b.0));
                    near.into_iter().map(|(d, s)| (s, d / amhs.vehicle_speed_m_s / 60.0 + amhs.ramp_min(d))).collect()
                })
                .collect();
            sim.stocker_lots = vec![0; sim.bays.len()];
            sim.crane_free = vec![vec![0.0; b.cranes.max(1) as usize]; sim.bays.len()];
            sim.stocker_room = if b.stocker_lots == 0 { usize::MAX } else { b.stocker_lots as usize };
            sim.handling = b.handling_min;
            let mut tools = vec![0u32; sim.bays.len()];
            for t in &sim.tools {
                tools[sim.groups[t.group].bay] += 1;
            }
            sim.buffer = Some(tools.iter().map(|&n| b.capacity(n) as usize).collect());
            sim.bay_lots = vec![0; sim.bays.len()];
            sim.parked = vec![Vec::new(); sim.bays.len()];
        }

        // Look-ahead batching: which groups batch.
        if input.scenario.batch_policy == BatchPolicy::LookAhead {
            sim.look_ahead = true;
            sim.batching = vec![false; sim.groups.len()];
            for (r, groups) in sim.step_groups.iter().enumerate() {
                for (k, &g) in groups.iter().enumerate() {
                    if sim.routes[r].steps[k].batch_size_lots > 1 {
                        sim.batching[g] = true;
                    }
                }
            }
            sim.due = vec![HashMap::new(); sim.groups.len()];
            sim.releases = vec![Vec::new(); sim.groups.len()];
            sim.released = vec![0; sim.groups.len()];
            sim.release_min = vec![0.0; sim.groups.len()];
            sim.ahead_releases = vec![Vec::new(); sim.groups.len()];
        }

        // Intrabay rails: lots ride from the bay's port to a tool's load port
        // and back (no vehicles needed there).
        if let (None, Some(amhs)) = (input.scenario.transport_min, input.amhs) {
            let ports: HashMap<&str, &str> = amhs
                .nodes
                .iter()
                .filter(|n| n.kind == NodeKind::Port)
                .filter_map(|n| n.tool_id.as_deref().map(|t| (t, n.id.as_str())))
                .collect();
            let per_min = amhs.vehicle_speed_m_s * 60.0;
            for t in 0..sim.tools.len() {
                let Some(&port) = ports.get(&*sim.tools[t].id) else { continue };
                // in from the group's bay (its queue), out to the tool's own bay
                let bay = format!("port-{}", sim.bays[sim.groups[sim.tools[t].group].bay]);
                let own = sim.tools[t].bay.map_or_else(|| bay.clone(), |b| format!("port-{}", sim.bays[b]));
                let inward = travel_path_m(amhs, &bay, port);
                if !inward.is_finite() {
                    return Err(SimError::NoIntrabayPath { bay, port: port.to_owned() });
                }
                let outward = travel_path_m(amhs, port, &own);
                if !outward.is_finite() {
                    return Err(SimError::NoIntrabayPath { bay: own, port: port.to_owned() });
                }
                sim.tools[t].port_node = Some(port.into());
                sim.tools[t].intrabay = Some((
                    HANDLING_MIN + inward / per_min + amhs.ramp_min(inward),
                    HANDLING_MIN + outward / per_min + amhs.ramp_min(outward),
                ));
                if sim.tools[t].bay.is_some() {
                    // delivered to its own bay first (deliver_to_tool_bay)
                    let own_in = travel_path_m(amhs, &own, port);
                    if !own_in.is_finite() {
                        return Err(SimError::NoIntrabayPath { bay: own, port: port.to_owned() });
                    }
                    sim.tools[t].own_in = HANDLING_MIN + own_in / per_min + amhs.ramp_min(own_in);
                }
            }
        }

        // Intrabay vehicles: so many in each bay with tools on its intrabay rail
        if input.scenario.intrabay_vehicles > 0 {
            sim.ib = (0..sim.bays.len()).map(|_| Vec::new()).collect();
            sim.ib_queue = (0..sim.bays.len()).map(|_| VecDeque::new()).collect();
            for t in 0..sim.tools.len() {
                if sim.tools[t].intrabay.is_none() {
                    continue;
                }
                let bay = sim.tool_bay(t);
                if sim.ib[bay].is_empty() {
                    let at: Name = format!("port-{}", sim.bays[bay]).into();
                    sim.ib[bay] = (0..input.scenario.intrabay_vehicles)
                        .map(|k| IbVehicle {
                            id: format!("IB-{}-{:02}", sim.bays[bay], k + 1).into(),
                            at: at.clone(),
                            busy: false,
                            flat: 0,
                            leg: None,
                            trip: None,
                            on: None,
                            waits_for: None,
                            stopped_since: None,
                            locked: 0,
                            lock_since: None,
                            blocked: 0.0,
                        })
                        .collect();
                }
            }
            if let Some(blocking) = &input.scenario.intrabay_blocking {
                let amhs = input.amhs.expect("intrabay rails have a graph");
                sim.ib_rail = Some(RailState::new(amhs, blocking));
                for b in 0..sim.ib.len() {
                    for v in 0..sim.ib[b].len() {
                        sim.ib[b][v].flat = sim.ib_flat.len();
                        sim.ib_flat.push((b, v));
                    }
                }
            }
        }

        // Vehicles, spread over the bays in turn.
        if input.scenario.vehicle_contention {
            let n = input.amhs.map_or(0, |a| a.vehicles);
            if n == 0 {
                return Err(SimError::NoVehicles);
            }
            let bays = sim.bays.len();
            sim.vehicles = (0..n as usize)
                .map(|k| Vehicle {
                    id: format!("V{:03}", k + 1).into(),
                    at: (bays > 0).then_some(k % bays.max(1)),
                    busy: false,
                    trip: None,
                    on: None,
                    waits_for: None,
                    stopped_since: None,
                    locked: 0,
                    lock_since: None,
                })
                .collect();
        }

        // Rail blocking: edge capacities from the spacing.
        if let Some(blocking) = &input.scenario.rail_blocking {
            if !input.scenario.vehicle_contention {
                return Err(SimError::BlockingWithoutContention);
            }
            let amhs = input.amhs.expect("contention has a graph");
            sim.rail = Some(RailState::new(amhs, blocking));
        }

        // Releases at a steady rate up to the horizon.
        let horizon = sim.horizon();
        for (pi, prod) in input.products.iter().enumerate() {
            let lots_per_month = prod.wafer_starts_per_month / f64::from(prod.lot_size);
            let interval = f64::from(MINUTES_PER_MONTH) / lots_per_month;
            let (mut n, mut t) = (0u64, 0.0);
            let mut rng = (prod.release_dist == ReleaseDist::Exponential).then(|| tool_rng(seed, &prod.id, "release"));
            let first = sim.step_groups[sim.product_route[pi]].first().copied();
            // more steps: the first batching group within them and the minutes to it
            let ahead = match (sim.look_ahead && sim.ahead_steps > 1, first) {
                (true, Some(g)) => {
                    let to_first = sim.move_min(sim.stocker, sim.groups[g].bay);
                    sim.ahead(sim.product_route[pi], 0).map(|(b, m)| (b, to_first + m))
                }
                _ => None,
            };
            while t < horizon {
                sim.at(t, Action::Release { product: pi, n });
                if let (true, Some(g)) = (sim.look_ahead, first) {
                    match ahead {
                        Some((b, m)) => sim.ahead_releases[b].push((t, m)),
                        None if sim.ahead_steps > 1 => {}
                        None => sim.releases[g].push(t),
                    }
                }
                n += 1;
                t = match rng.as_mut() {
                    Some(r) => t + r.expovariate(1.0 / interval),
                    None => n as f64 * interval,
                };
            }
        }
        if sim.look_ahead {
            for g in 0..sim.groups.len() {
                sim.releases[g].sort_by(f64::total_cmp);
                sim.ahead_releases[g].sort_by(|a, b| a.0.total_cmp(&b.0));
                let bay = sim.groups[g].bay;
                sim.release_min[g] = sim.move_min(sim.stocker, bay);
            }
        }
        Ok(sim)
    }

    fn horizon(&self) -> f64 {
        self.input.scenario.horizon_h * 60.0
    }

    fn at(&mut self, t: f64, action: Action) {
        self.heap.push(Reverse(Pending { t, seq: self.seq, action }));
        self.seq += 1;
    }

    fn sample_ttf_min(&mut self, tool: usize) -> f64 {
        let tl = &mut self.tools[tool];
        sample_ttf_h(tl.eq.expect("only tools that can fail are scheduled"), &mut tl.rng).expect("MTBF known") * 60.0
    }

    /// Restarts the tool's failure clock at `now` from virtual age `age_h`
    /// and schedules its next failure.
    fn reborn(&mut self, tool: usize, now: f64, age_h: f64) {
        let tl = &mut self.tools[tool];
        tl.age0_h = age_h;
        tl.born_at = now;
        let eq = tl.eq.expect("only tools that can fail are scheduled");
        let t = now + sample_residual_ttf_h(eq, &mut tl.rng, age_h).expect("MTBF known") * 60.0;
        self.schedule_failure(tool, now, t);
    }

    /// A repair or maintenance renews the tool: its age is 0 from `now`, so
    /// a PM starting at once takes its share off that, not the age before.
    fn restart_clock(&mut self, tool: usize, now: f64) {
        let tl = &mut self.tools[tool];
        tl.age0_h = 0.0;
        tl.born_at = now;
    }

    /// Draws the next failure from age 0, unless a PM that restores the tool
    /// runs (it started at once, or while the tool was down): its end does.
    fn reborn_unless_pm(&mut self, tool: usize, now: f64) {
        let tl = &mut self.tools[tool];
        if tl.in_pm && tl.renew_at_pm_end {
            tl.age0_h = 0.0;
        } else {
            self.reborn(tool, now, 0.0);
        }
    }

    /// Schedules the tool's next failure at `t` and, if its condition
    /// monitoring detects it, the alarm ahead of it.
    fn schedule_failure(&mut self, tool: usize, now: f64, t: f64) {
        let seed = self.input.scenario.seed;
        let tl = &mut self.tools[tool];
        tl.life += 1;
        tl.fail_t = t;
        let life = tl.life;
        let alarm = tl.eq.and_then(|e| e.monitoring.as_ref()).and_then(|m| {
            let detected = m.recall >= 1.0
                || tl.monitor_rng.get_or_insert_with(|| tool_rng(seed, &tl.id, "monitor")).random() < m.recall;
            detected.then(|| (t - m.lead_h * 60.0).max(now))
        });
        self.at(t, Action::Fail { tool, life });
        if let Some(at) = alarm {
            self.at(at, Action::Alarm { tool, life });
        }
    }

    /// Schedules the tool's next false alarm, if its monitoring has any.
    fn schedule_false_alarm(&mut self, tool: usize, now: f64) {
        let seed = self.input.scenario.seed;
        let tl = &mut self.tools[tool];
        let Some(m) = tl.eq.and_then(|e| e.monitoring.as_ref()).filter(|m| m.false_alarms_per_week > 0.0) else {
            return;
        };
        let rate = m.false_alarms_per_week / (7.0 * 24.0 * 60.0);
        let rng = tl.false_alarm_rng.get_or_insert_with(|| tool_rng(seed, &tl.id, "false_alarm"));
        let t = now + rng.expovariate(rate);
        self.at(t, Action::FalseAlarm { tool });
    }

    /// Pauses the tool's job for `pause` minutes (a failure or a maintenance):
    /// its remaining time, and a setup under way, resume afterwards. Returns
    /// whether there was a job.
    fn pause_job(&mut self, tool: usize, now: f64, pause: f64) -> bool {
        let tl = &mut self.tools[tool];
        let Some(job) = tl.job.as_mut() else { return false };
        tl.epoch += 1;
        if job.waiting > 0 {
            // its lots are still on their way: it starts no earlier than this
            job.paused_until = job.paused_until.max(now + pause);
            return true;
        }
        job.end = now + pause + (job.end - now);
        let (end, epoch) = (job.end, tl.epoch);
        if job.prod_at > now {
            // paused during a setup: it too resumes afterwards
            job.prod_at = now + pause + (job.prod_at - now);
            let prod_at = job.prod_at;
            self.at(prod_at, Action::SetupDone { tool, epoch });
        }
        self.at(end, Action::Done { tool, epoch });
        true
    }

    /// Whether the failure at `now` scraps the tool's job
    /// (`EquipmentType::scrap_on_failure`): only one being processed.
    fn scraps(&mut self, tool: usize, now: f64) -> bool {
        let seed = self.input.scenario.seed;
        let tl = &mut self.tools[tool];
        let p = tl.eq.map_or(0.0, |e| e.scrap_on_failure);
        if p <= 0.0 || !tl.job.as_ref().is_some_and(|j| j.waiting == 0 && j.prod_at <= now) {
            return false;
        }
        tl.scrap_rng.get_or_insert_with(|| tool_rng(seed, &tl.id, "scrap")).random() < p
    }

    /// Scraps the tool's job: its lots leave the line where they are.
    fn scrap_job(&mut self, tool: usize, now: f64) {
        let tl = &mut self.tools[tool];
        tl.epoch += 1; // its Done is stale
        let job = tl.job.take().expect("a job to scrap");
        for lot in job.batch {
            self.emit_lot(now, EventKind::LotScrap, lot, Some(tool), true);
            self.events.last_mut().expect("just pushed").value = Some(f64::from(self.lots[lot].wafers));
            self.expect(lot, None, now);
            self.leave_gates(lot, now, |_| true);
            self.reserve(lot, None, now);
            if self.control {
                self.in_line -= 1;
                self.bn_load -= std::mem::take(&mut self.lots[lot].bn_left);
            }
        }
        if self.control {
            self.admit(now);
        }
    }

    /// Takes the tool out of its group's free list; whether it was free.
    fn take_free(&mut self, tool: usize) -> bool {
        let g = &mut self.groups[self.tools[tool].group];
        let pos = g.free.iter().position(|&t| t == tool);
        if let Some(pos) = pos {
            g.free.remove(pos);
        }
        pos.is_some()
    }

    /// A condition alarm: recorded, then answered by the maintenance policy.
    /// A false one has no `value` (minutes to the failure).
    fn condition_alarm(&mut self, tool: usize, now: f64, real: bool) {
        let mut e = event(now, EventKind::ConditionAlarm);
        e.tool_id = Some(self.tools[tool].id.clone());
        e.value = real.then(|| self.tools[tool].fail_t - now);
        self.events.push(e);
        self.ask_policy(tool, now, now);
    }

    /// Asks the maintenance policy about the alarm raised at `since` and acts on its answer.
    fn ask_policy(&mut self, tool: usize, now: f64, since: f64) {
        let Some(policy) = self.policy.as_ref() else { return };
        let tl = &self.tools[tool];
        let pm_in_min = if tl.pm_due.is_empty() {
            let next = tl.pm_next.iter().copied().fold(f64::INFINITY, f64::min);
            next.is_finite().then_some(next - now)
        } else {
            Some(0.0)
        };
        let (mut tools, mut tools_up) = (0, 0);
        for t in self.tools.iter().filter(|t| t.group == tl.group) {
            tools += 1;
            tools_up += usize::from(!t.down && !t.in_pm);
        }
        let lead_h = self.monitoring(tool).lead_h;
        let state = match &tl.job {
            _ if tl.in_pm => "PM",
            Some(job) if job.waiting > 0 => "LOAD",
            Some(job) if job.prod_at > now => "SETUP",
            Some(_) => "PROD",
            None => "IDLE",
        };
        let g = &self.groups[tl.group];
        let ctx = AlarmContext::new(&tl.id, &g.tg.id, state, g.queue.len(), now).with(|c| {
            c.tools = tools;
            c.tools_up = tools_up;
            c.pm_in_min = pm_in_min;
            c.lead_h = lead_h;
            c.alarm_age_min = now - since;
        });
        let action = policy.on_alarm(&ctx);
        if policy.failed() {
            if self.halt.is_none() {
                let name = self.input.scenario.maintenance_policy.clone().unwrap_or_default();
                self.halt = Some(SimError::PolicyFailed { policy: name, t_min: now });
            }
            return;
        }
        match action {
            MaintenanceAction::Ignore => return,
            MaintenanceAction::Defer(min) => {
                let tl = &mut self.tools[tool];
                tl.deferred = true;
                let life = tl.life;
                self.at(now + min.max(0.0), Action::Reask { tool, life, since });
                return;
            }
            MaintenanceAction::WithPm if pm_in_min.is_some() => {
                self.tools[tool].maint_with_pm = true;
                if !self.tools[tool].pm_due.is_empty() && (self.take_free(tool) || self.unblock(tool)) {
                    self.start_pm(tool, now);
                }
                return;
            }
            _ => {}
        }
        if self.take_free(tool) || self.unblock(tool) {
            self.start_maintenance(tool, now);
        } else if action == MaintenanceAction::Now && !self.tools[tool].in_pm {
            let hours = self.monitoring(tool).maintenance_h;
            self.pause_job(tool, now, hours * 60.0);
            self.start_maintenance(tool, now);
        } else {
            self.tools[tool].maint_due = true;
        }
    }

    fn monitoring(&self, tool: usize) -> &'a ConditionMonitoring {
        self.tools[tool].eq.and_then(|e| e.monitoring.as_ref()).expect("only monitored tools raise alarms")
    }

    /// Starts a maintenance after a condition alarm: it cancels the coming
    /// failure, and a new time to failure is drawn when it ends.
    fn start_maintenance(&mut self, tool: usize, now: f64) {
        let hours = self.monitoring(tool).maintenance_h;
        let tl = &mut self.tools[tool];
        tl.maint_due = false;
        tl.life += 1;
        tl.in_pm = true;
        self.unbind_tool(tool, now);
        let tl = &mut self.tools[tool];
        let mut e = event(now, EventKind::PredictiveMaintenance);
        e.tool_id = Some(tl.id.clone());
        e.value = Some(tl.fail_t - now);
        self.events.push(e);
        self.emit_tool_state(now, tool, "PM");
        self.at(now + hours * 60.0, Action::MaintEnd { tool });
    }

    fn sample_ttr_min(&mut self, tool: usize) -> f64 {
        let tl = &mut self.tools[tool];
        sample_ttr_h(tl.eq.expect("only tools that can fail are scheduled"), &mut tl.rng).expect("MTTR known") * 60.0
    }

    /// Minutes to repair a major failure at `now` (`EquipmentType::major_failure`);
    /// `None` when the failure is not one.
    fn major_ttr_min(&mut self, tool: usize, now: f64) -> Option<f64> {
        let seed = self.input.scenario.seed;
        let tl = &mut self.tools[tool];
        let eq = tl.eq?;
        let m = eq.major_failure.as_ref()?;
        if tl.age0_h + (now - tl.born_at) / 60.0 < m.from_age_h {
            return None;
        }
        let rng = tl.major_rng.get_or_insert_with(|| tool_rng(seed, &tl.id, "major"));
        (rng.random() < m.probability).then(|| sample_major_ttr_h(eq, rng).map(|h| h * 60.0))?
    }

    fn step_id(&self, lot: usize) -> Name {
        let l = &self.lots[lot];
        self.step_names[l.route][l.step].clone()
    }

    fn emit_tool_state(&mut self, t: f64, tool: usize, state: &'static str) {
        let mut e = event(t, EventKind::ToolState);
        e.tool_id = Some(self.tools[tool].id.clone());
        e.state = Some(self.state_name(state));
        self.events.push(e);
    }

    /// The shared text of a tool state.
    fn state_name(&mut self, state: &'static str) -> Name {
        self.states.entry(state).or_insert_with(|| state.into()).clone()
    }

    /// Releases lot `n` of `product` into the line; `planned`: when it was
    /// due for release (release control; the event's value is the wait).
    fn release(&mut self, product: usize, n: u64, now: f64, planned: Option<f64>) {
        let prod = &self.input.products[product];
        let route = self.product_route[product];
        let id: Name = format!("{}-L{n:05}", prod.id).into();
        let due_t = now + prod.due_flow_factor * self.remaining[route][0];
        let (wafers, rank) = (prod.lot_size, (prod.super_hot, prod.priority));
        let (windows, gates, ran_on, drifted_on) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        let bay = self.stocker;
        self.lots.push(Lot {
            id,
            route,
            step: 0,
            bay,
            from_tool: None,
            to_tool: None,
            release_t: now,
            due_t,
            wafers,
            rank,
            windows,
            gates,
            ran_on,
            drifted_on,
            park: None,
            placed: false,
            held: false,
            port: None,
            due_at: None,
            work_at: None,
            bn_left: 0.0,
            reserved_at: None,
            aim: None,
            bound: None,
        });
        let lot = self.lots.len() - 1;
        let mut e = event(now, EventKind::LotRelease);
        e.lot_id = Some(self.lots[lot].id.clone());
        if self.control {
            self.in_line += 1;
            e.value = Some(now - planned.unwrap_or(now));
            self.bottleneck_left(lot, 0);
        }
        self.events.push(e);
        self.next_step(lot, now);
    }

    /// A lot has shipped: with release control, the first orders waiting
    /// take its place.
    fn ship(&mut self, lot: usize, now: f64) {
        self.emit_lot(now, EventKind::LotShip, lot, None, false);
        // a reservation ahead for a step it skipped
        self.reserve(lot, None, now);
        if self.control {
            self.in_line -= 1;
            self.lots[lot].bn_left = 0.0; // its last steps were counted at their track-ins
            self.admit(now);
        }
    }

    /// Moves the tool `lot` holds (a super hot lot) to `group` (none: frees
    /// it). A group that lost the hold looks at its queue again.
    fn reserve(&mut self, lot: usize, group: Option<usize>, now: f64) {
        let old = self.lots[lot].reserved_at;
        if old == group {
            return;
        }
        if let Some(g) = group {
            self.groups[g].reserved += 1;
        }
        self.lots[lot].reserved_at = group;
        if let Some(o) = old {
            self.groups[o].reserved -= 1;
            self.at(now, Action::BatchTimeout { group: o });
        }
    }

    /// Whether the line has room for another lot (release control).
    fn has_room(&self) -> bool {
        self.wip_cap.is_none_or(|cap| self.in_line < cap) && self.bn_cap.is_none_or(|cap| self.bn_load < cap)
    }

    /// Releases the orders waiting while the line has room.
    fn admit(&mut self, now: f64) {
        while self.has_room() {
            let Some((product, n, planned)) = self.orders.pop_front() else { break };
            self.release(product, n, now, Some(planned));
        }
    }

    /// Workload release: counts the lot's bottleneck work from `step` on;
    /// true when that lowered the work.
    fn bottleneck_left(&mut self, lot: usize, step: usize) -> bool {
        if self.bn_cap.is_none() {
            return false;
        }
        let left = self.bn_after[self.lots[lot].route][step];
        let old = std::mem::replace(&mut self.lots[lot].bn_left, left);
        self.bn_load += left - old;
        left < old
    }

    fn emit_lot(&mut self, t: f64, kind: EventKind, lot: usize, tool: Option<usize>, step: bool) {
        let mut e = event(t, kind);
        e.lot_id = Some(self.lots[lot].id.clone());
        e.tool_id = tool.map(|i| self.tools[i].id.clone());
        e.step_id = step.then(|| self.step_id(lot));
        self.events.push(e);
    }

    /// Minutes of a loaded move from `src` (`None`: the line's start) to `dst`, handling included.
    fn move_min(&mut self, src: Option<usize>, dst: usize) -> f64 {
        match (self.input.scenario.transport_min, self.input.amhs, src) {
            (Some(dt), _, _) => dt,
            (None, Some(amhs), Some(src)) => *self
                .travel
                .entry((src, dst))
                .or_insert_with(|| travel_time_min(amhs, &self.bays[src], &self.bays[dst], HANDLING_MIN)),
            _ => 1.0,
        }
    }

    /// Minutes of the loaded move starting now: [`Sim::move_min`], drawn
    /// within `transport_min` +/- `transport_offset_min` when that is set
    /// (the plans, e.g. look-ahead batching, use the mean).
    fn move_draw(&mut self, src: Option<usize>, dst: usize) -> f64 {
        let mean = self.move_min(src, dst);
        match &mut self.transport {
            Some(rng) => uniform(rng, mean, self.input.scenario.transport_offset_min),
            None => mean,
        }
    }

    /// Minutes from the load port of the tool the lot left to its bay's port
    /// (intrabay rails), once per track-out.
    fn outward_min(&mut self, lot: usize) -> f64 {
        let tool = self.lots[lot].from_tool.take();
        tool.and_then(|t| self.tools[t].intrabay).map_or(0.0, |(_, outward)| outward)
    }

    /// Minutes a vehicle drives empty from `from` to `to`; nothing from or to
    /// the line's start, or with a fixed transport time.
    fn empty_min(&mut self, from: Option<usize>, to: Option<usize>) -> f64 {
        match (self.input.scenario.transport_min, self.input.amhs, from, to) {
            (None, Some(amhs), Some(a), Some(b)) if a != b => *self.empty.entry((a, b)).or_insert_with(|| {
                let d = travel_path_m(amhs, &format!("port-{}", self.bays[a]), &format!("port-{}", self.bays[b]));
                d / amhs.vehicle_speed_m_s / 60.0 + amhs.ramp_min(d)
            }),
            _ => 0.0,
        }
    }

    /// Sends free vehicles to waiting lots: the lot of the highest rank that
    /// asked first gets the free vehicle nearest to it (the lowest index on a tie).
    fn dispatch_vehicles(&mut self, now: f64) {
        while !self.requests.is_empty() {
            let free: Vec<usize> = (0..self.vehicles.len()).filter(|&v| !self.vehicles[v].busy).collect();
            if free.is_empty() {
                return;
            }
            let lots = &self.lots;
            let k = (0..self.requests.len())
                .min_by_key(|&k| (Reverse(lots[self.requests[k]].rank), k))
                .expect("requests are not empty");
            let lot = self.requests.remove(k);
            let src = self.lots[lot].bay;
            let mut best: Option<(f64, usize)> = None;
            for v in free {
                let d = self.empty_min(self.vehicles[v].at, src);
                if best.is_none_or(|(b, _)| d < b) {
                    best = Some((d, v));
                }
            }
            let (empty, vehicle) = best.expect("a vehicle is free");
            self.vehicles[vehicle].busy = true;
            if self.rail.is_some() {
                let from = self.vehicles[vehicle].at;
                self.start_trip(vehicle, from, src, TripEnd::Fetch(lot), now);
            } else {
                self.at(now + empty, Action::Pickup { lot, vehicle, empty });
            }
        }
    }

    /// Sends a vehicle from bay `from` to bay `to` along the rail (rail
    /// blocking); from or to the line's start it gets there at once.
    fn start_trip(&mut self, vehicle: usize, from: Option<usize>, to: Option<usize>, end: TripEnd, now: f64) {
        let path = match (from, to) {
            (Some(a), Some(b)) if a != b => {
                let rail = self.rail.as_mut().expect("rail blocking");
                let port = |b: usize| rail.port.get(&format!("port-{}", self.bays[b])).copied();
                match (port(a), port(b)) {
                    (Some(pa), Some(pb)) => {
                        let amhs = self.input.amhs.expect("contention has a graph");
                        // an unreachable port gets no path: the vehicle is there at once
                        let path = rail.paths.entry((pa, pb)).or_insert_with(|| {
                            shortest_path_edges(amhs, &amhs.nodes[pa].id, &amhs.nodes[pb].id).unwrap_or_default()
                        });
                        path.clone()
                    }
                    _ => Vec::new(),
                }
            }
            _ => Vec::new(),
        };
        // speeding up and slowing down: the vehicle sets off later
        let ramp = match self.input.amhs {
            Some(amhs) if amhs.vehicle_accel_m_s2.is_some() => {
                amhs.ramp_min(path.iter().map(|&e| amhs.edges[e].travel_m(amhs.vehicle_speed_m_s)).sum())
            }
            _ => 0.0,
        };
        self.vehicles[vehicle].trip = Some(Trip { path, next: 0, start_t: now, end });
        self.vehicles[vehicle].locked = 0;
        if ramp > 0.0 {
            self.at(now + ramp, Action::Hop { vehicle });
        } else {
            self.hop(vehicle, now);
        }
    }

    /// A vehicle at the end of its edge (or starting): enters the next edge if
    /// it has room, else waits for it; at the end of the path the trip ends.
    fn hop(&mut self, vehicle: usize, now: f64) {
        if let Some(edge) = self.vehicles[vehicle].on {
            let rail = self.rail.as_mut().expect("rail blocking");
            if rail.held[edge] >= rail.lanes[edge] {
                // a vehicle loads on the line ahead: wait behind it
                rail.stopped[edge].push_back(vehicle);
                self.vehicles[vehicle].stopped_since = Some(now);
                return;
            }
        }
        let trip = self.vehicles[vehicle].trip.as_ref().expect("a hop belongs to a trip");
        let Some(&next) = trip.path.get(trip.next) else {
            if let Some(edge) = self.vehicles[vehicle].on.take() {
                self.leave(edge, now);
            }
            self.end_trip(vehicle, now);
            return;
        };
        let rail = self.rail.as_mut().expect("rail blocking");
        let v = &mut self.vehicles[vehicle];
        let trip = v.trip.as_ref().expect("checked");
        match rail.reserve(&trip.path, trip.next, v.locked) {
            Some(j) => v.locked = j,
            None => {
                // oncoming vehicles on the single track ahead: wait for them
                rail.lock_waiters.push(vehicle);
                v.lock_since = Some(now);
                return;
            }
        }
        if rail.occ[next] >= rail.cap[next] {
            rail.waiting[next].push_back(vehicle);
            self.vehicles[vehicle].waits_for = Some((next, now));
            self.check_deadlock(now);
            return;
        }
        rail.occ[next] += 1;
        let dt = rail.minutes[next];
        let v = &mut self.vehicles[vehicle];
        v.trip.as_mut().expect("checked").next += 1;
        let left = v.on.replace(next);
        self.at(now + dt, Action::Hop { vehicle });
        if let Some(edge) = left {
            self.leave(edge, now);
        }
    }

    /// A vehicle leaves `edge`: the ones waiting for it move on while it
    /// has room (one stopped behind a vehicle loading ahead does not take
    /// the place).
    fn leave(&mut self, edge: usize, now: f64) {
        let rail = self.rail.as_mut().expect("rail blocking");
        rail.occ[edge] -= 1;
        if rail.release(edge) {
            // the track is free: the vehicles waiting for oncoming ones try again
            for w in std::mem::take(&mut rail.lock_waiters) {
                let since = self.vehicles[w].lock_since.take().expect("a vehicle waiting for the track");
                if let Some(TripEnd::Deliver(lot) | TripEnd::Fetch(lot)) =
                    self.vehicles[w].trip.as_ref().map(|t| &t.end)
                {
                    *self.blocked.entry(*lot).or_insert(0.0) += now - since;
                }
                self.hop(w, now);
            }
        }
        loop {
            let rail = self.rail.as_mut().expect("rail blocking");
            if rail.occ[edge] >= rail.cap[edge] {
                break;
            }
            let Some(w) = rail.waiting[edge].pop_front() else { break };
            let (_, since) = self.vehicles[w].waits_for.take().expect("a waiting vehicle");
            if let Some(TripEnd::Deliver(lot) | TripEnd::Fetch(lot)) = self.vehicles[w].trip.as_ref().map(|t| &t.end) {
                *self.blocked.entry(*lot).or_insert(0.0) += now - since;
            }
            self.hop(w, now);
        }
    }

    /// Ports on the line: a vehicle at the end of `path` loads or unloads on
    /// the main line for `minutes`; nobody leaves the edge it stands at the
    /// end of (the edge into the spur's junction, or into the port itself).
    fn hold(&mut self, path: &[usize], minutes: f64, now: f64) {
        let rail = self.rail.as_mut().expect("rail blocking");
        let Some(edge) = rail.hold_edge(path) else { return };
        self.at(now + minutes, Action::Unhold { edge });
    }

    /// A vehicle done loading on the line: the ones behind it drive on.
    fn unhold(&mut self, edge: usize, now: f64) {
        let rail = self.rail.as_mut().expect("rail blocking");
        rail.held[edge] -= 1;
        loop {
            let rail = self.rail.as_mut().expect("rail blocking");
            if rail.held[edge] >= rail.lanes[edge] {
                break;
            }
            let Some(w) = rail.stopped[edge].pop_front() else { break };
            let since = self.vehicles[w].stopped_since.take().expect("a stopped vehicle");
            if let Some(TripEnd::Deliver(lot) | TripEnd::Fetch(lot)) = self.vehicles[w].trip.as_ref().map(|t| &t.end) {
                *self.blocked.entry(*lot).or_insert(0.0) += now - since;
            }
            self.hop(w, now);
        }
    }

    /// Stops the run when waiting vehicles wait only for each other.
    fn check_deadlock(&mut self, now: f64) {
        let on: Vec<Option<usize>> = self.vehicles.iter().map(|v| v.on).collect();
        let waits: Vec<Option<usize>> = self.vehicles.iter().map(|v| v.waits_for.map(|w| w.0)).collect();
        let stuck = stuck_vehicles(&on, &waits);
        if !stuck.is_empty() {
            let vehicles = stuck.iter().map(|&v| self.vehicles[v].id.to_string()).collect();
            self.halt = Some(SimError::RailDeadlock { t_min: now, vehicles });
        }
    }

    /// The vehicle got there: it loads the lot, or delivers it.
    fn end_trip(&mut self, vehicle: usize, now: f64) {
        let trip = self.vehicles[vehicle].trip.take().expect("a trip ends");
        match trip.end {
            TripEnd::Fetch(lot) => {
                let (_, dst) = self.destination(lot);
                let l = &self.lots[lot];
                let src = l.bay;
                let mut e = event(now, EventKind::MoveStart);
                e.lot_id = Some(l.id.clone());
                e.location = Some(self.place(src));
                e.vehicle_id = Some(self.vehicles[vehicle].id.clone());
                e.value = Some(now - trip.start_t);
                self.events.push(e);
                if self.rail.as_ref().is_some_and(|r| r.on_line) {
                    // loading takes half the handling, standing on the line
                    self.hold(&trip.path, HANDLING_MIN / 2.0, now);
                    self.at(now + HANDLING_MIN / 2.0, Action::Carry { vehicle, lot });
                    return;
                }
                self.carrying.insert(lot, vehicle);
                self.start_trip(vehicle, src, Some(dst), TripEnd::Deliver(lot), now);
            }
            TripEnd::Deliver(lot) => {
                let (group, dst) = self.destination(lot);
                self.vehicles[vehicle].at = Some(dst);
                // loading and unloading, and the way out of the tool the lot left
                let mut handling = HANDLING_MIN;
                if self.rail.as_ref().is_some_and(|r| r.on_line) {
                    // unloading: the other half, standing on the line
                    handling = HANDLING_MIN / 2.0;
                    self.hold(&trip.path, handling, now);
                }
                let dt = handling + self.outward_min(lot);
                self.blocked.entry(lot).or_insert(0.0);
                let arrive = self.arrival(lot, group);
                self.at(now + dt, arrive);
                self.at(now + dt, Action::VehicleFree { vehicle });
            }
        }
    }

    /// Where the lot goes: its step's tool group (and that group's bay), or,
    /// done with its route, the line's stocker.
    fn destination(&self, lot: usize) -> (Option<usize>, usize) {
        let l = &self.lots[lot];
        if let Some(t) = l.to_tool.or(l.aim) {
            return (Some(self.tools[t].group), self.tool_bay(t));
        }
        match self.step_groups[l.route].get(l.step) {
            Some(&group) => (Some(group), l.park.unwrap_or(self.groups[group].bay)),
            None => (None, self.stocker.expect("only lots with a stocker move after their last step")),
        }
    }

    /// The bay a tool stands in: its own, or its group's.
    fn tool_bay(&self, tool: usize) -> usize {
        self.tools[tool].bay.unwrap_or(self.groups[self.tools[tool].group].bay)
    }

    /// Minutes from the port of the tool's bay to its load port, handling included.
    fn in_min(&self, tool: usize) -> f64 {
        let tl = &self.tools[tool];
        if tl.bay.is_some() { tl.own_in } else { tl.intrabay.map_or(0.0, |(inward, _)| inward) }
    }

    /// `Scenario::send_to_free_tool`: with no tool free in the group's bay,
    /// the lot aims at the free tool in another bay nearest to it that no
    /// other lot aims at.
    fn aim(&mut self, lot: usize, group: usize) {
        let g = &self.groups[group];
        if g.free.iter().any(|&t| self.tools[t].bay.is_none()) {
            return;
        }
        let candidates: Vec<(usize, usize)> = g
            .free
            .iter()
            .filter_map(|&t| self.tools[t].bay.filter(|_| self.tools[t].aimed == 0).map(|b| (t, b)))
            .collect();
        let here = self.lots[lot].bay;
        let mut best: Option<(usize, f64)> = None;
        for (t, b) in candidates {
            let minutes = self.move_min(here, b);
            if best.is_none_or(|(_, m)| minutes < m) {
                best = Some((t, minutes));
            }
        }
        if let Some((t, _)) = best {
            self.lots[lot].aim = Some(t);
            self.tools[t].aimed += 1;
        }
    }

    /// `Scenario::pre_dispatch`: binds the lot to the tool of `group` ready
    /// for it first: the later of its arrival at the tool's bay and the end
    /// of the tool's job plus the work already bound to it (tools down or in
    /// a PM are left out, and with LTL dedication all but the lot's tool;
    /// with none left the lot stays unbound). Earliest wins,
    /// the first tool on a tie; the lot moves to that tool's bay.
    fn bind(&mut self, lot: usize, group: usize, now: f64) {
        let here = self.lots[lot].bay;
        let l = &self.lots[lot];
        let s = &self.routes[l.route].steps[l.step];
        let minutes = s.process_time_min / f64::from(s.batch_size_lots.max(1));
        // LTL dedication: only the tool its earlier step ran on
        let must = dedicated_tool(&self.lots, &self.dedicated, lot);
        let mut best: Option<(usize, f64)> = None;
        for k in 0..self.members[group].len() {
            let t = self.members[group][k];
            let tl = &self.tools[t];
            if tl.down || tl.in_pm || must.is_some_and(|d| d != t) {
                continue;
            }
            let free_at = match &tl.job {
                None => now,
                Some(j) if j.waiting > 0 => (j.start + j.setup_min).max(now) + j.process_min,
                Some(j) => j.end.max(now),
            } + tl.bound_min;
            let ready = (now + self.move_min(here, self.tool_bay(t))).max(free_at);
            if best.is_none_or(|(_, r)| ready < r) {
                best = Some((t, ready));
            }
        }
        let Some((t, _)) = best else { return };
        self.lots[lot].bound = Some((t, minutes));
        self.lots[lot].aim = Some(t);
        let tl = &mut self.tools[t];
        tl.aimed += 1;
        tl.bound.push(lot);
        tl.bound_min += minutes;
    }

    /// Frees a lot of its binding (at its track-in).
    fn unbind(&mut self, lot: usize) {
        if let Some((t, minutes)) = self.lots[lot].bound.take() {
            let tl = &mut self.tools[t];
            tl.bound.retain(|&l| l != lot);
            tl.bound_min = if tl.bound.is_empty() { 0.0 } else { tl.bound_min - minutes };
        }
    }

    /// A tool fails or goes into a PM: the lots bound to it may run on any
    /// tool of the group (those on their way still go to its bay).
    fn unbind_tool(&mut self, tool: usize, now: f64) {
        let lots = std::mem::take(&mut self.tools[tool].bound);
        if lots.is_empty() {
            return;
        }
        for &lot in &lots {
            self.lots[lot].bound = None;
        }
        self.tools[tool].bound_min = 0.0;
        self.at(now, Action::BatchTimeout { group: self.tools[tool].group });
    }

    /// The action when a move of `lot` ends.
    fn arrival(&self, lot: usize, group: Option<usize>) -> Action {
        match group {
            _ if self.lots[lot].to_tool.is_some() => Action::Delivered { lot },
            _ if self.lots[lot].park.is_some() => Action::Park { lot },
            Some(group) => Action::Arrive { lot, group },
            None => Action::Store { lot },
        }
    }

    /// Bay buffers: stored lots for `bay` move there while it has room, the
    /// highest rank first, then the one stored first.
    fn unpark(&mut self, bay: usize, now: f64) {
        let Some(cap) = self.buffer.as_ref().map(|c| c[bay]) else { return };
        while self.bay_lots[bay] < cap && !self.parked[bay].is_empty() {
            let lots = &self.lots;
            let top = self.parked[bay].iter().map(|p| lots[p.0].rank).max().expect("not empty");
            let k = self.parked[bay].iter().position(|p| lots[p.0].rank == top).expect("the top rank is there");
            let (lot, since) = self.parked[bay].remove(k);
            self.bay_lots[bay] += 1;
            self.lots[lot].placed = true;
            if std::mem::take(&mut self.lots[lot].held) {
                // waited where it was: it sets off at once
                let mut e = event(now, EventKind::Retrieve);
                e.lot_id = Some(self.lots[lot].id.clone());
                e.step_id = Some(self.step_id(lot));
                e.location = Some(self.location(lot));
                e.value = Some(now - since);
                self.events.push(e);
                let port = self.lots[lot].port.take();
                self.transport(lot, now);
                if let Some(tool) = port {
                    self.leave_port(tool, now);
                }
                continue;
            }
            let end = self.crane(lot, now);
            if end > now {
                self.at(end, Action::Retrieved { lot, since });
            } else {
                self.retrieved(lot, since, now);
            }
        }
    }

    /// When the crane of the stocker `lot` is at (or going to) is done with
    /// it, booked from `now`.
    fn crane(&mut self, lot: usize, now: f64) -> f64 {
        let s = self.lots[lot].bay.expect("a stored lot is at a stocker");
        if self.handling <= 0.0 {
            return now;
        }
        let cranes = &mut self.crane_free[s];
        let k = (0..cranes.len()).min_by(|&a, &b| cranes[a].total_cmp(&cranes[b])).expect("a crane");
        let end = cranes[k].max(now) + self.handling;
        cranes[k] = end;
        end
    }

    /// A held lot left the port of `tool`: a tool blocked by its full port
    /// takes work again.
    fn leave_port(&mut self, tool: usize, now: f64) {
        let tl = &mut self.tools[tool];
        tl.on_port -= 1;
        if tl.blocked && tl.on_port < self.port_lots {
            tl.blocked = false;
            self.release_tool(tool, now);
        }
    }

    /// The tool groups blocked for good: all their tools blocked, every lot on
    /// their ports bound for a full bay whose tool groups are all blocked for
    /// good too (the largest such set; empty when the line can still move).
    fn port_deadlock(&self) -> Vec<String> {
        let cap = self.buffer.as_ref().expect("ports with bay buffers");
        let mut stuck: Vec<bool> = self
            .members
            .iter()
            .map(|tools| !tools.is_empty() && tools.iter().all(|&t| self.tools[t].blocked))
            .collect();
        // bound for: (group of the tool whose port the lot is on, its bay)
        let mut waits = Vec::new();
        for (bay, parked) in self.parked.iter().enumerate() {
            for &(lot, _) in parked {
                if let Some(t) = self.lots[lot].port {
                    waits.push((self.tools[t].group, bay));
                }
            }
        }
        loop {
            let bay_stuck: Vec<bool> = (0..self.bays.len())
                .map(|b| {
                    self.bay_lots.get(b).is_some_and(|&n| n >= cap[b])
                        && (0..self.groups.len()).filter(|&g| self.groups[g].bay == b).all(|g| stuck[g])
                })
                .collect();
            let mut changed = false;
            for &(g, bay) in &waits {
                if stuck[g] && !bay_stuck[bay] {
                    stuck[g] = false;
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }
        (0..self.groups.len()).filter(|&g| stuck[g]).map(|g| self.groups[g].tg.id.clone()).collect()
    }

    /// Takes a tool out of BLOCKED (for a PM, maintenance or failure); whether it was.
    fn unblock(&mut self, tool: usize) -> bool {
        std::mem::take(&mut self.tools[tool].blocked)
    }

    /// Where the lot is: its bay (or stocker), or the start.
    fn location(&self, lot: usize) -> Name {
        self.place(self.lots[lot].bay)
    }

    /// A bay's (or stocker's) name, or the start's.
    fn place(&self, bay: Option<usize>) -> Name {
        bay.map_or_else(|| self.start.clone(), |b| self.bays[b].clone())
    }

    /// A stored lot leaves its stocker for its bay.
    fn retrieved(&mut self, lot: usize, since: f64, now: f64) {
        let s = self.lots[lot].bay.expect("a stored lot is at a stocker");
        self.stocker_lots[s] -= 1;
        let mut e = event(now, EventKind::Retrieve);
        e.lot_id = Some(self.lots[lot].id.clone());
        e.step_id = Some(self.step_id(lot));
        e.location = Some(self.bays[s].clone());
        e.value = Some(now - since);
        self.events.push(e);
        self.transport(lot, now);
    }

    /// A lot is put away in its stocker: it waits there for its bay.
    fn stored(&mut self, lot: usize, now: f64) {
        let mut e = event(now, EventKind::Store);
        e.lot_id = Some(self.lots[lot].id.clone());
        e.step_id = Some(self.step_id(lot));
        e.location = self.lots[lot].bay.map(|s| self.bays[s].clone());
        self.events.push(e);
        let l = &self.lots[lot];
        let bay = self.groups[self.step_groups[l.route][l.step]].bay;
        self.parked[bay].push((lot, now));
        self.unpark(bay, now); // a place may have freed on the way
    }

    /// WINQ: minutes of work a tool of the group of `lot`'s next step has
    /// waiting (running jobs' rest plus the lots queued there or on their
    /// way, over the group's tools); 0 after its last step.
    fn next_work(&self, lot: usize, now: f64) -> f64 {
        let l = &self.lots[lot];
        let Some(&g) = self.step_groups[l.route].get(l.step + 1) else { return 0.0 };
        let tools = &self.members[g];
        let running: f64 = tools
            .iter()
            .filter_map(|&t| self.tools[t].job.as_ref())
            .map(|j| if j.waiting > 0 { j.setup_min + j.process_min } else { (j.end - now).max(0.0) })
            .sum();
        (running + self.work[g].max(0.0)) / tools.len().max(1) as f64
    }

    /// Look-ahead batching over several steps: the first batching group
    /// among the route's steps from `step` on (at most `ahead_steps`) and
    /// the minutes from arriving at `step`'s group to arriving there: each
    /// step before it its queue (lots queued x minutes a lot / tools), its
    /// process and the move on.
    fn ahead(&mut self, route: usize, step: usize) -> Option<(usize, f64)> {
        let groups = self.step_groups[route].clone();
        let mut minutes = 0.0;
        for j in step..(step + self.ahead_steps).min(groups.len()) {
            let g = groups[j];
            if self.batching[g] {
                return Some((g, minutes));
            }
            let s = &self.routes[route].steps[j];
            let per_lot = s.process_time_min / f64::from(s.batch_size_lots.max(1));
            let queued = self.groups[g].queue.len() as f64;
            minutes += s.process_time_min + queued * per_lot / self.members[g].len().max(1) as f64;
            if let Some(&next) = groups.get(j + 1) {
                minutes += self.move_min(Some(self.groups[g].bay), self.groups[next].bay);
            }
        }
        None
    }

    /// Look-ahead batching: `lot` is due at `group` (if it batches) at `eta`,
    /// and no longer at the one it was due at.
    fn expect(&mut self, lot: usize, group: Option<usize>, eta: f64) {
        if !self.look_ahead {
            return;
        }
        if let Some(g) = self.lots[lot].due_at.take() {
            self.due[g].remove(&lot);
        }
        if let Some(g) = group.filter(|&g| self.batching[g]) {
            self.due[g].insert(lot, eta);
            self.lots[lot].due_at = Some(g);
        }
    }

    /// Sends a lot tracked in at a tool in another bay on to that bay: by
    /// vehicle under contention, else in the move time.
    fn deliver(&mut self, lot: usize, now: f64) {
        let l = &self.lots[lot];
        if !self.vehicles.is_empty() {
            let mut e = event(now, EventKind::MoveRequest);
            e.lot_id = Some(l.id.clone());
            e.location = Some(self.place(l.bay));
            self.events.push(e);
            self.requests.push(lot);
            self.dispatch_vehicles(now);
            return;
        }
        let (_, dst) = self.destination(lot);
        let dt = self.move_draw(l.bay, dst);
        let l = &self.lots[lot];
        let mut e = event(now, EventKind::MoveStart);
        e.lot_id = Some(l.id.clone());
        e.location = Some(self.place(l.bay));
        self.events.push(e);
        self.at(now + dt, Action::Delivered { lot });
    }

    /// A lot got to its tool's bay; with the job's last one there, the
    /// lots ride to the load port and the job is timed.
    fn delivered(&mut self, lot: usize, now: f64) {
        let tool = self.lots[lot].to_tool.take().expect("a delivered lot has a tool");
        let bay = self.tool_bay(tool);
        self.lots[lot].bay = Some(bay);
        let mut e = event(now, EventKind::MoveEnd);
        e.lot_id = Some(self.lots[lot].id.clone());
        e.location = Some(self.bays[bay].clone());
        e.vehicle_id = self.carrying.remove(&lot).map(|v| self.vehicles[v].id.clone());
        e.value = self.blocked.remove(&lot);
        self.events.push(e);
        let own_in = self.in_min(tool);
        self.at_tool(tool, now, own_in);
    }

    /// One of a waiting job's lots got there; with the last, the job is
    /// timed: processing starts after the setup and `in_min` from now.
    fn at_tool(&mut self, tool: usize, now: f64, in_min: f64) {
        let tl = &mut self.tools[tool];
        let job = tl.job.as_mut().expect("a delivery is for a job");
        job.waiting -= 1;
        if job.waiting > 0 {
            return;
        }
        job.prod_at = (job.start + job.setup_min).max(now + in_min).max(job.paused_until);
        job.end = job.prod_at + job.process_min;
        let (prod_at, end, epoch) = (job.prod_at, job.end, tl.epoch);
        let down = tl.down || tl.in_pm;
        if prod_at > now {
            self.at(prod_at, Action::SetupDone { tool, epoch });
        } else if !down {
            self.emit_tool_state(now, tool, "PROD");
        }
        self.at(end, Action::Done { tool, epoch });
    }

    fn transport(&mut self, lot: usize, now: f64) {
        // with intrabay vehicles, first from the tool's load port to the bay's port
        if !self.ib.is_empty()
            && let Some(t) = self.lots[lot].from_tool
            && self.tools[t].intrabay.is_some()
        {
            self.request_leg(lot, t, false, now);
            return;
        }
        let (group, _) = self.destination(lot);
        if let (Some(cap), Some(g)) = (self.buffer.as_ref(), group) {
            // a full bay: to the nearest stocker instead (not super hot lots)
            // (the one with room where crane backlog + rail minutes to the
            // bay is least; none nearer than the one the lot is in, or all
            // full: the bay anyway)
            let bay = self.groups[g].bay;
            let full = self.bay_lots[bay] >= cap[bay] && !self.lots[lot].rank.0;
            if full && self.hold_at_origin && !self.lots[lot].placed {
                // it waits where it is until its bay has room
                self.expect(lot, None, now);
                self.lots[lot].held = true;
                if let Some(tool) = self.lots[lot].from_tool.filter(|_| self.port_lots > 0) {
                    self.tools[tool].on_port += 1;
                    self.lots[lot].port = Some(tool);
                }
                let mut e = event(now, EventKind::Store);
                e.lot_id = Some(self.lots[lot].id.clone());
                e.step_id = Some(self.step_id(lot));
                e.location = Some(self.location(lot));
                self.events.push(e);
                self.parked[bay].push((lot, now));
                return;
            }
            let here = self.lots[lot].bay;
            let mut park: Option<(usize, f64)> = None;
            if full {
                for &(s, minutes) in self.park_at[bay].iter().take_while(|p| Some(p.0) != here) {
                    if self.stocker_lots[s] >= self.stocker_room {
                        continue;
                    }
                    let free = self.crane_free[s].iter().copied().fold(f64::INFINITY, f64::min);
                    let cost = (free - now).max(0.0) + minutes;
                    if park.is_none_or(|(_, c)| cost < c) {
                        park = Some((s, cost));
                    }
                }
            }
            let park = park.map(|(s, _)| s);
            if std::mem::take(&mut self.lots[lot].placed) {
                // retrieved: its place is counted
            } else if let Some(s) = park {
                self.lots[lot].park = Some(s);
                self.stocker_lots[s] += 1;
            } else {
                self.bay_lots[bay] += 1;
            }
        }
        if let (true, Some(g), None) = (self.to_free_tool, group, self.lots[lot].to_tool) {
            self.aim(lot, g);
        }
        if let (true, Some(g), None, None) = (self.pre_dispatch, group, self.lots[lot].to_tool, self.lots[lot].bound)
            && self.groups[g].has_dedication
            && !self.lots[lot].rank.0
        {
            self.bind(lot, g, now);
        }
        let (group, dst) = self.destination(lot);
        if let (true, Some(g), None) = (self.track_work, group, self.lots[lot].work_at) {
            let l = &self.lots[lot];
            let s = &self.routes[l.route].steps[l.step];
            let minutes = s.process_time_min / f64::from(s.batch_size_lots.max(1));
            self.work[g] += minutes;
            self.lots[lot].work_at = Some((g, minutes));
        }
        if self.look_ahead {
            // due at its group, unless it goes to a stocker first
            let due = if self.lots[lot].park.is_some() { None } else { group };
            let eta = now + self.move_min(self.lots[lot].bay, dst);
            if self.ahead_steps > 1 && due.is_some() {
                // or at a batching group a few steps on
                let (route, step) = (self.lots[lot].route, self.lots[lot].step);
                match self.ahead(route, step) {
                    Some((g, m)) => self.expect(lot, Some(g), eta + m),
                    None => self.expect(lot, None, eta),
                }
            } else {
                self.expect(lot, due, eta);
            }
        }
        if self.lots[lot].rank.0 {
            self.reserve(lot, group, now);
        }
        let l = &self.lots[lot];
        if !self.vehicles.is_empty() {
            let mut e = event(now, EventKind::MoveRequest);
            e.lot_id = Some(l.id.clone());
            e.location = Some(self.place(l.bay));
            self.events.push(e);
            self.requests.push(lot);
            self.dispatch_vehicles(now);
            return;
        }
        let dt = self.move_draw(l.bay, dst) + self.outward_min(lot);
        let l = &self.lots[lot];
        let mut e = event(now, EventKind::MoveStart);
        e.lot_id = Some(l.id.clone());
        e.location = Some(self.place(l.bay));
        self.events.push(e);
        let arrive = self.arrival(lot, group);
        self.at(now + dt, arrive);
    }

    /// Asks for an intrabay vehicle of the tool's bay for the lot's ride to
    /// (`inward`) or from the tool's load port.
    fn request_leg(&mut self, lot: usize, tool: usize, inward: bool, now: f64) {
        let bay = self.tool_bay(tool);
        self.ib_queue[bay].push_back(IbLeg { lot, tool, inward, since: now });
        self.dispatch_ib(bay, now);
    }

    /// Rail nodes a ride starts and ends at: the group's bay port and the
    /// tool's load port inward, the load port and its bay's port outward.
    fn leg_ends(&self, leg: &IbLeg) -> (Name, Name) {
        let tl = &self.tools[leg.tool];
        let port = tl.port_node.clone().expect("a tool with intrabay times has a load port");
        if leg.inward {
            (format!("port-{}", self.bays[self.groups[tl.group].bay]).into(), port)
        } else {
            (port, format!("port-{}", self.bays[self.tool_bay(leg.tool)]).into())
        }
    }

    /// Minutes an intrabay vehicle drives empty from `from` to `to`.
    fn ib_empty_min(&mut self, from: &Name, to: &Name) -> f64 {
        if from == to {
            return 0.0;
        }
        let amhs = self.input.amhs.expect("intrabay rails have a graph");
        *self.ib_empty.entry((from.clone(), to.clone())).or_insert_with(|| {
            let d = travel_path_m(amhs, from, to);
            if d.is_finite() { d / amhs.vehicle_speed_m_s / 60.0 + amhs.ramp_min(d) } else { f64::INFINITY }
        })
    }

    /// Sends the bay's free intrabay vehicles to its waiting rides, first
    /// come first served, each the free vehicle nearest to the ride's start.
    fn dispatch_ib(&mut self, bay: usize, now: f64) {
        while let Some(leg) = self.ib_queue[bay].front() {
            let (src, dst) = self.leg_ends(leg);
            let mut best: Option<(usize, f64)> = None;
            for v in 0..self.ib[bay].len() {
                if self.ib[bay][v].busy {
                    continue;
                }
                let at = self.ib[bay][v].at.clone();
                let m = self.ib_empty_min(&at, &src);
                if best.is_none_or(|(_, b)| m < b) {
                    best = Some((v, m));
                }
            }
            let Some((v, empty)) = best else { return };
            let leg = self.ib_queue[bay].pop_front().expect("checked");
            let (inward, outward) = self.tools[leg.tool].intrabay.expect("a ride is on an intrabay rail");
            let loaded = if leg.inward { inward } else { outward };
            let veh = &mut self.ib[bay][v];
            veh.busy = true;
            let from = std::mem::replace(&mut veh.at, dst);
            let vehicle_id = veh.id.clone();
            let mut e = event(now, EventKind::IntrabayMove);
            e.lot_id = Some(self.lots[leg.lot].id.clone());
            e.tool_id = Some(self.tools[leg.tool].id.clone());
            e.vehicle_id = Some(vehicle_id);
            e.location = Some(self.bays[bay].clone());
            e.value = Some(now - leg.since);
            self.events.push(e);
            if self.ib_rail.is_some() {
                let veh = &mut self.ib[bay][v];
                veh.leg = Some(leg);
                veh.blocked = 0.0;
                self.ib_start_trip(bay, v, &from, &src, false, now);
                continue;
            }
            let done = Action::IntrabayDone { bay, vehicle: v, lot: leg.lot, tool: leg.tool, inward: leg.inward };
            let empty = if empty.is_finite() { empty } else { 0.0 };
            self.at(now + empty + loaded, done);
        }
    }

    /// Intrabay blocking: sends a bay's vehicle from rail node `from` to `to`,
    /// empty to fetch its lot or `loaded`.
    fn ib_start_trip(&mut self, bay: usize, v: usize, from: &str, to: &str, loaded: bool, now: f64) {
        let amhs = self.input.amhs.expect("intrabay rails have a graph");
        let path = self.ib_rail.as_mut().expect("intrabay blocking").path(amhs, from, to);
        // speeding up and slowing down: the vehicle sets off later
        let ramp = if amhs.vehicle_accel_m_s2.is_some() {
            amhs.ramp_min(path.iter().map(|&e| amhs.edges[e].travel_m(amhs.vehicle_speed_m_s)).sum())
        } else {
            0.0
        };
        self.ib[bay][v].trip = Some((path, 0, loaded));
        self.ib[bay][v].locked = 0;
        if ramp > 0.0 {
            self.at(now + ramp, Action::IbHop { bay, vehicle: v });
        } else {
            self.ib_hop(bay, v, now);
        }
    }

    /// An intrabay vehicle at the end of its edge (or starting): enters the
    /// next edge if it has room, else waits for it; at the end its run ends.
    fn ib_hop(&mut self, bay: usize, v: usize, now: f64) {
        let flat = self.ib[bay][v].flat;
        if let Some(edge) = self.ib[bay][v].on {
            let rail = self.ib_rail.as_mut().expect("intrabay blocking");
            if rail.held[edge] >= rail.lanes[edge] {
                // a vehicle loads on the rail ahead: wait behind it
                rail.stopped[edge].push_back(flat);
                self.ib[bay][v].stopped_since = Some(now);
                return;
            }
        }
        let (path, next, _) = self.ib[bay][v].trip.as_ref().expect("a hop belongs to a run");
        let Some(&edge) = path.get(*next) else {
            if let Some(edge) = self.ib[bay][v].on.take() {
                self.ib_leave(edge, now);
            }
            self.ib_end_trip(bay, v, now);
            return;
        };
        let rail = self.ib_rail.as_mut().expect("intrabay blocking");
        let veh = &mut self.ib[bay][v];
        let (path, next, _) = veh.trip.as_ref().expect("checked");
        match rail.reserve(path, *next, veh.locked) {
            Some(j) => veh.locked = j,
            None => {
                // oncoming vehicles on the single track ahead: wait for them
                rail.lock_waiters.push(flat);
                veh.lock_since = Some(now);
                return;
            }
        }
        if rail.occ[edge] >= rail.cap[edge] {
            rail.waiting[edge].push_back(flat);
            self.ib[bay][v].waits_for = Some((edge, now));
            self.ib_check_deadlock(now);
            return;
        }
        rail.occ[edge] += 1;
        let dt = rail.minutes[edge];
        let veh = &mut self.ib[bay][v];
        veh.trip.as_mut().expect("checked").1 += 1;
        let left = veh.on.replace(edge);
        self.at(now + dt, Action::IbHop { bay, vehicle: v });
        if let Some(edge) = left {
            self.ib_leave(edge, now);
        }
    }

    /// An intrabay vehicle leaves `edge`: the ones waiting for it move on
    /// while it has room (one stopped behind a vehicle loading ahead does
    /// not take the place).
    fn ib_leave(&mut self, edge: usize, now: f64) {
        let rail = self.ib_rail.as_mut().expect("intrabay blocking");
        rail.occ[edge] -= 1;
        if rail.release(edge) {
            // the track is free: the vehicles waiting for oncoming ones try again
            for w in std::mem::take(&mut rail.lock_waiters) {
                let (b, v) = self.ib_flat[w];
                let since = self.ib[b][v].lock_since.take().expect("a vehicle waiting for the track");
                self.ib[b][v].blocked += now - since;
                self.ib_hop(b, v, now);
            }
        }
        loop {
            let rail = self.ib_rail.as_mut().expect("intrabay blocking");
            if rail.occ[edge] >= rail.cap[edge] {
                break;
            }
            let Some(w) = rail.waiting[edge].pop_front() else { break };
            let (b, v) = self.ib_flat[w];
            let (_, since) = self.ib[b][v].waits_for.take().expect("a waiting vehicle");
            self.ib[b][v].blocked += now - since;
            self.ib_hop(b, v, now);
        }
    }

    /// Ports on the rail: an intrabay vehicle at the end of `path` loads or
    /// unloads standing on it for `minutes`.
    fn ib_hold(&mut self, path: &[usize], minutes: f64, now: f64) {
        let rail = self.ib_rail.as_mut().expect("intrabay blocking");
        let Some(edge) = rail.hold_edge(path) else { return };
        self.at(now + minutes, Action::IbUnhold { edge });
    }

    /// An intrabay vehicle done loading on the rail: the ones behind it drive on.
    fn ib_unhold(&mut self, edge: usize, now: f64) {
        self.ib_rail.as_mut().expect("intrabay blocking").held[edge] -= 1;
        loop {
            let rail = self.ib_rail.as_mut().expect("intrabay blocking");
            if rail.held[edge] >= rail.lanes[edge] {
                break;
            }
            let Some(w) = rail.stopped[edge].pop_front() else { break };
            let (b, v) = self.ib_flat[w];
            let since = self.ib[b][v].stopped_since.take().expect("a stopped vehicle");
            self.ib[b][v].blocked += now - since;
            self.ib_hop(b, v, now);
        }
    }

    /// Stops the run when waiting intrabay vehicles wait only for each other.
    fn ib_check_deadlock(&mut self, now: f64) {
        let all = || self.ib_flat.iter().map(|&(b, v)| &self.ib[b][v]);
        let on: Vec<Option<usize>> = all().map(|v| v.on).collect();
        let waits: Vec<Option<usize>> = all().map(|v| v.waits_for.map(|w| w.0)).collect();
        let stuck = stuck_vehicles(&on, &waits);
        if !stuck.is_empty() {
            let vehicles = stuck
                .iter()
                .map(|&k| {
                    let (b, v) = self.ib_flat[k];
                    self.ib[b][v].id.to_string()
                })
                .collect();
            self.halt = Some(SimError::RailDeadlock { t_min: now, vehicles });
        }
    }

    /// An intrabay vehicle got to the end of its run: it loads the lot (half
    /// the handling on the rail with ports on the line) and carries it, or
    /// unloads it.
    fn ib_end_trip(&mut self, bay: usize, v: usize, now: f64) {
        let (path, _, loaded) = self.ib[bay][v].trip.take().expect("a run ends");
        let on_line = self.ib_rail.as_ref().is_some_and(|r| r.on_line);
        let leg = self.ib[bay][v].leg.expect("a busy vehicle has a ride");
        if !loaded {
            if on_line {
                self.ib_hold(&path, HANDLING_MIN / 2.0, now);
                self.at(now + HANDLING_MIN / 2.0, Action::IbCarry { bay, vehicle: v });
            } else {
                self.ib_carry(bay, v, now);
            }
            return;
        }
        let mut handling = HANDLING_MIN;
        if on_line {
            handling = HANDLING_MIN / 2.0;
            self.ib_hold(&path, handling, now);
        }
        let veh = &mut self.ib[bay][v];
        let mut e = event(now, EventKind::IntrabayArrive);
        e.lot_id = Some(self.lots[leg.lot].id.clone());
        e.tool_id = Some(self.tools[leg.tool].id.clone());
        e.vehicle_id = Some(veh.id.clone());
        e.location = Some(self.bays[bay].clone());
        e.value = Some(std::mem::take(&mut veh.blocked));
        veh.leg = None;
        self.events.push(e);
        let done = Action::IntrabayDone { bay, vehicle: v, lot: leg.lot, tool: leg.tool, inward: leg.inward };
        self.at(now + handling, done);
    }

    /// An intrabay vehicle has its lot: it drives it to the ride's end.
    fn ib_carry(&mut self, bay: usize, v: usize, now: f64) {
        let leg = self.ib[bay][v].leg.expect("a busy vehicle has a ride");
        let (src, dst) = self.leg_ends(&leg);
        self.ib_start_trip(bay, v, &src, &dst, true, now);
    }

    fn try_start(&mut self, gi: usize, now: f64) {
        let max_wait = self.input.scenario.max_batch_wait_min;
        loop {
            let g = &self.groups[gi];
            if g.free.is_empty() || g.queue.is_empty() {
                return;
            }
            let (lots, dedicated, tools) = (&self.lots, &self.dedicated, &self.tools);
            let may_run = |lot: usize, tool: usize| dedicated_tool(lots, dedicated, lot).is_none_or(|d| d == tool);
            // LTL dedication: the free tool that can run the lot nearest the head
            // (one already in that lot's setup state on a tie), and how many lots
            // it can run with their oldest arrival
            let chosen = if g.has_dedication {
                let mut best: Option<(usize, usize)> = None; // (queue index, free position)
                for (p, &t) in g.free.iter().enumerate() {
                    let Some(k) = (0..g.queue.len()).find(|&k| may_run(g.queue_lots[k], t)) else { continue };
                    let l = &lots[g.queue_lots[k]];
                    let want = self.routes[l.route].steps[l.step].setup.as_deref();
                    let set_up = |t: usize| g.has_setups && want.is_some() && tools[t].setup == want;
                    if best.is_none_or(|(bk, bp)| k < bk || (k == bk && !set_up(g.free[bp]) && set_up(t))) {
                        best = Some((k, p));
                    }
                }
                let Some((head, p)) = best else { return };
                let runnable = (0..g.queue.len()).filter(|&k| may_run(g.queue_lots[k], g.free[p]));
                let (n, oldest) = runnable.fold((0, f64::INFINITY), |(n, o), k| (n + 1, o.min(g.queue[k].arrival_t)));
                Some((head, p, n, oldest))
            } else {
                None
            };
            // Batch size and process time come from the step of the lot at the head of the queue.
            let first = &self.lots[g.queue_lots[chosen.map_or(0, |c| c.0)]];
            let super_hot = first.rank.0;
            if !super_hot && g.free.len() <= g.reserved {
                return; // the free tools are held for super hot lots in transit
            }
            let step = &self.routes[first.route].steps[first.step];
            let (batch_size, process_time) = (step.batch_size_lots as usize, step.process_time_min);
            let (waiting, oldest) = match chosen {
                Some((_, _, n, oldest)) => (n, oldest),
                None => (g.queue.len(), g.queue.iter().map(|q| q.arrival_t).fold(f64::INFINITY, f64::min)),
            };
            let oldest_wait = now - oldest;
            // look-ahead: start now unless waiting for lots due before the wait
            // ends takes fewer tool minutes per lot
            let deadline = now + max_wait - oldest_wait;
            let start_now = self.look_ahead && waiting < batch_size && {
                // due: lots on their way or in process, and lots still to be released
                let mut etas: Vec<f64> = if self.ahead_steps > 1 {
                    // forecasts already past are stale: the lot is held up somewhere
                    self.due[gi].values().copied().filter(|&t| t <= deadline && t >= now).collect()
                } else {
                    self.due[gi].values().copied().filter(|&t| t <= deadline).collect()
                };
                if self.ahead_steps > 1 {
                    let (rel, k) = (&self.ahead_releases[gi], &mut self.released[gi]);
                    while *k < rel.len() && rel[*k].0 < now {
                        *k += 1;
                    }
                    // a lot is due no earlier than its release
                    let soon = rel[*k..].iter().take_while(|r| r.0 <= deadline);
                    etas.extend(soon.map(|&(t, m)| t + m).filter(|&t| t <= deadline));
                } else {
                    let (rel, k) = (&self.releases[gi], &mut self.released[gi]);
                    while *k < rel.len() && rel[*k] < now {
                        *k += 1;
                    }
                    let travel = self.release_min[gi];
                    etas.extend(rel[*k..].iter().map(|&t| t + travel).take_while(|&t| t <= deadline));
                }
                if self.wait_weight > 0.0 {
                    !waiting_pays_weighted(&etas, now, waiting, batch_size, process_time, self.wait_weight)
                } else {
                    !waiting_pays(&etas, now, waiting, batch_size, process_time)
                }
            };
            if !super_hot && waiting < batch_size && oldest_wait < max_wait && !start_now {
                // Wait for a fuller batch, but not longer than max_batch_wait_min.
                let timeout = deadline;
                // Past 2^19 min (~364 days) the remaining wait can round away, so the
                // timeout lands on `now` again and the Python reference loops forever
                // there. Treat a timeout that cannot advance time as expired.
                if timeout > now {
                    self.at(timeout, Action::BatchTimeout { group: gi });
                    return;
                }
            }
            // WINQ: the work waiting at each queued lot's next group
            let next_work: Option<Vec<f64>> = self.groups[gi]
                .wants_next_work
                .then(|| self.groups[gi].queue_lots.iter().map(|&l| self.next_work(l, now)).collect());
            let (lots, routes, tools, dedicated) = (&self.lots, &self.routes, &self.tools, &self.dedicated);
            let step_of = |lot: usize| &routes[lots[lot].route].steps[lots[lot].step];
            let g = &mut self.groups[gi];
            if let Some(w) = next_work {
                for (q, w) in g.queue.iter_mut().zip(w) {
                    q.next_work_min = w;
                }
            }
            // with setups, a free tool already set up for the head lot's step, if there is one
            let want = step.setup.as_deref();
            let pos = match (want, chosen) {
                (_, Some((_, p, _, _))) => p,
                (Some(_), None) if g.has_setups => g.free.iter().position(|&t| tools[t].setup == want).unwrap_or(0),
                // a free tool in the bay of the head lot
                _ if self.to_free_tool => {
                    let at = lots[g.queue_lots[0]].bay;
                    g.free.iter().position(|&t| Some(tools[t].bay.unwrap_or(g.bay)) == at).unwrap_or(0)
                }
                _ => 0,
            };
            let tool = g.free.remove(pos);
            let mut setup_state = tools[tool].setup;
            let mut batch = Vec::with_capacity(batch_size);
            while !g.queue.is_empty() && batch.len() < batch_size {
                // the dispatcher chooses among the lots of the highest rank: the
                // queue's first n, or (LTL dedication) those in `fits`
                let (n, mut fits) = if g.has_dedication {
                    let may = |k: &usize| dedicated_tool(lots, dedicated, g.queue_lots[*k]).is_none_or(|d| d == tool);
                    let mut runnable = (0..g.queue.len()).filter(may).peekable();
                    let Some(&k0) = runnable.peek() else { break };
                    let top = lots[g.queue_lots[k0]].rank;
                    let fits: Vec<usize> = runnable.take_while(|&k| lots[g.queue_lots[k]].rank == top).collect();
                    (fits.len(), Some(fits))
                } else {
                    let top = lots[g.queue_lots[0]].rank;
                    (g.queue_lots.iter().take_while(|&&l| lots[l].rank == top).count(), None)
                };
                if g.has_setups {
                    for k in fits.clone().unwrap_or_else(|| (0..n).collect()) {
                        let need = setup_need(step_of(g.queue_lots[k]), setup_state, tools[tool].eq);
                        g.queue[k].setup_min = need.unwrap_or(0.0);
                    }
                }
                // in a setup campaign: only lots that keep the tool's state, if any wait
                if tools[tool].campaign_left > 0 {
                    let state = tools[tool].setup;
                    let keeps = |k: &usize| step_of(g.queue_lots[*k]).setup.as_deref().is_none_or(|s| Some(s) == state);
                    let kept: Vec<usize> =
                        fits.clone().unwrap_or_else(|| (0..n).collect()).into_iter().filter(keeps).collect();
                    if !kept.is_empty() && kept.len() < n {
                        fits = Some(kept);
                    }
                }
                let i = if let Some(fits) = fits {
                    let sub: Vec<QueueEntry> = fits.iter().map(|&k| g.queue[k].clone()).collect();
                    let j = g.dispatcher.pick(&sub, now);
                    assert!(j < sub.len(), "dispatcher {:?} picked {j} of {}", g.tg.dispatch_rule, sub.len());
                    fits[j]
                } else {
                    let i = g.dispatcher.pick(&g.queue[..n], now);
                    assert!(i < n, "dispatcher {:?} picked {i} of {n}", g.tg.dispatch_rule);
                    i
                };
                g.queue.remove(i);
                let lot = g.queue_lots.remove(i);
                if batch.is_empty() && g.has_setups {
                    // the batch runs the first picked lot's step; later picks are
                    // weighed against the setup state it leaves the tool in
                    setup_state = step_of(lot).setup.as_deref().or(setup_state);
                }
                batch.push(lot);
            }
            // Without setups the batch takes the head lot's process time (as in the
            // Python reference); with setups it takes the first picked lot's step.
            let (process_time, offset, setup) = if g.has_setups {
                let s = step_of(batch[0]);
                let setup = setup_need(s, tools[tool].setup, tools[tool].eq).map(|m| (m, s.setup.as_deref()));
                (s.process_time_min, s.process_time_offset_min, setup)
            } else {
                (process_time, step.process_time_offset_min, None)
            };
            // a timed recipe sets the time from the job's wafers
            let run_step = if g.has_setups { step_of(batch[0]) } else { step };
            let recipe = run_step.recipe_id.as_deref().and_then(|r| self.input.recipes.get(r));
            let timed = recipe.and_then(|r| r.job_min(batch.iter().map(|&l| lots[l].wafers).sum()));
            let process_time = timed.unwrap_or(process_time);
            let process_time = if offset > 0.0 {
                let tl = &mut self.tools[tool];
                let rng = tl.process_rng.get_or_insert_with(|| tool_rng(self.input.scenario.seed, &tl.id, "process"));
                let t = uniform(rng, process_time, offset);
                if timed.is_some() { t.max(0.0) } else { t }
            } else {
                process_time
            };
            let setup_min = setup.map_or(0.0, |(m, _)| m);
            if self.halt.is_none() && self.groups[gi].dispatcher.failed() {
                let tg = &self.groups[gi].tg;
                let (group, rule) = (tg.id.clone(), tg.dispatch_rule.clone());
                self.halt = Some(SimError::DispatcherFailed { group, rule, t_min: now });
            }
            // the lots ride the intrabay rail to the tool meanwhile, or first
            // on to the tool's bay when it stands in another one
            // (with send_to_free_tool or pre_dispatch: the lots not in the tool's bay yet)
            for &lot in &batch {
                self.unbind(lot);
            }
            let tool_bay = self.tool_bay(tool);
            let rides: Vec<usize> = if self.to_free_tool || self.pre_dispatch {
                batch.iter().copied().filter(|&l| self.lots[l].bay != Some(tool_bay)).collect()
            } else if self.to_tool_bay && self.tools[tool].bay.is_some() {
                batch.clone()
            } else {
                Vec::new()
            };
            let to_bay = !rides.is_empty();
            // intrabay vehicles carry the lots to the load port
            let ib_in = !self.ib.is_empty() && !to_bay && self.tools[tool].intrabay.is_some();
            let deliver_min = match self.tools[tool].intrabay {
                _ if to_bay || ib_in => f64::INFINITY,
                _ if self.to_free_tool || self.pre_dispatch => self.in_min(tool),
                inward => inward.map_or(0.0, |(inward, _)| inward),
            };
            let tl = &mut self.tools[tool];
            match setup {
                Some((_, Some(state))) if tl.setup != Some(state) => {
                    // a change of state starts a campaign; this job is its first run
                    let change = tl.eq.and_then(|e| e.setup_change(tl.setup, state));
                    tl.campaign_left = change.map_or(0, |c| c.min_runs - 1);
                    tl.setup = Some(state);
                }
                _ => tl.campaign_left = tl.campaign_left.saturating_sub(1),
            }
            let state = if setup_min > 0.0 && !to_bay {
                "SETUP"
            } else if deliver_min > 0.0 {
                "LOAD"
            } else {
                "PROD"
            };
            self.emit_tool_state(now, tool, state);
            let mut opened = false;
            for &lot in &batch {
                let l = &mut self.lots[lot];
                if self.referenced[l.route][l.step] {
                    // a later step runs on this tool (LTL dedication)
                    l.ran_on.retain(|r| r.0 != l.step);
                    l.ran_on.push((l.step, tool));
                }
                if self.tools[tool].eq.is_some_and(|e| e.drift.is_some()) {
                    // its process drifts: a rework step later in the loop counts it
                    l.drifted_on.retain(|r| r.0 != l.step);
                    l.drifted_on.push((l.step, tool));
                }
                self.emit_lot(now, EventKind::TrackIn, lot, Some(tool), true);
                if self.reserve_ahead && self.lots[lot].rank.0 {
                    let l = &self.lots[lot];
                    let next = self.step_groups[l.route].get(l.step + 1).copied();
                    self.reserve(lot, next, now);
                }
                self.close_windows(lot, tool, now);
                if let Some((g, minutes)) = self.lots[lot].work_at.take() {
                    self.work[g] -= minutes;
                }
                let next = self.lots[lot].step + 1;
                if self.bottleneck_left(lot, next) {
                    opened = true;
                }
            }
            if opened {
                self.at(now, Action::Open);
            }
            let prod_at = now + setup_min.max(deliver_min);
            let end = prod_at + process_time;
            if self.look_ahead {
                // due at their next step's group when the job ends and they have moved
                for &lot in &batch {
                    let l = &self.lots[lot];
                    let (route, step) = (l.route, l.step);
                    let Some(&next) = self.step_groups[route].get(step + 1) else { continue };
                    let eta = end + self.move_min(Some(self.groups[gi].bay), self.groups[next].bay);
                    if self.ahead_steps > 1 {
                        match self.ahead(route, step + 1) {
                            Some((g, m)) => self.expect(lot, Some(g), eta + m),
                            None => self.expect(lot, None, eta),
                        }
                    } else {
                        self.expect(lot, Some(next), eta);
                    }
                }
            }
            let taken = batch.len();
            if to_bay || ib_in {
                for &lot in &rides {
                    self.lots[lot].to_tool = Some(tool);
                }
                let lots = if to_bay { rides } else { batch.clone() };
                let waiting = lots.len();
                self.tools[tool].job = Some(Job {
                    batch,
                    end,
                    prod_at,
                    waiting,
                    start: now,
                    setup_min,
                    process_min: process_time,
                    paused_until: now,
                });
                if self.buffer.is_some() {
                    let bay = self.groups[gi].bay;
                    self.bay_lots[bay] -= taken;
                    self.unpark(bay, now);
                }
                for lot in lots {
                    if to_bay {
                        self.deliver(lot, now);
                    } else {
                        self.request_leg(lot, tool, true, now);
                    }
                }
                continue;
            }
            self.tools[tool].job = Some(Job {
                batch,
                end,
                prod_at,
                waiting: 0,
                start: now,
                setup_min,
                process_min: process_time,
                paused_until: now,
            });
            if self.buffer.is_some() {
                // the lots left the bay's buffer for the tool
                let bay = self.groups[gi].bay;
                self.bay_lots[bay] -= taken;
                self.unpark(bay, now);
            }
            let epoch = self.tools[tool].epoch;
            if prod_at > now {
                self.at(prod_at, Action::SetupDone { tool, epoch });
            }
            self.at(end, Action::Done { tool, epoch });
        }
    }

    /// Ends the lot's critical queue times at the step it tracks in at (and
    /// any whose end step it skipped), recording a violation for a late one.
    fn close_windows(&mut self, lot: usize, tool: usize, now: f64) {
        let step = self.lots[lot].step;
        self.leave_gates(lot, now, |g| g.end <= step);
        let l = &mut self.lots[lot];
        if l.windows.is_empty() {
            return;
        }
        let step = l.step;
        let mut late = None;
        l.windows.retain(|&(_, end, deadline)| {
            if end == step && now > deadline {
                late = Some(late.map_or(now - deadline, |m: f64| m.max(now - deadline)));
            }
            end > step
        });
        if let Some(over) = late {
            let mut e = event(now, EventKind::QueueTimeViolation);
            e.lot_id = Some(self.lots[lot].id.clone());
            e.tool_id = Some(self.tools[tool].id.clone());
            e.step_id = Some(self.step_id(lot));
            e.value = Some(over);
            self.events.push(e);
        }
    }

    /// After track-out: sends the lot back for rework, or on to the next
    /// step, opening the step's critical queue time.
    fn finish_step(&mut self, lot: usize, tool: usize, now: f64) {
        let (route, step) = (self.lots[lot].route, self.lots[lot].step);
        if let Some((to, base)) = self.rework_to[route][step] {
            // process drift: the largest of the loop's tools, this one included
            let drift = self.lots[lot]
                .drifted_on
                .iter()
                .filter(|r| (to..=step).contains(&r.0))
                .filter_map(|r| {
                    let d = self.tools[r.1].eq.and_then(|e| e.drift.as_ref())?;
                    Some((d.added((now - self.tools[r.1].renewed_at) / 1440.0), d.max_rework))
                })
                .fold(None, |m: Option<(f64, f64)>, (a, cap)| match m {
                    Some((b, c)) if b >= a => Some((b, c)),
                    _ => Some((a, cap)),
                });
            let p = match drift {
                Some((added, cap)) => (base + added).min(base.max(cap)),
                None => base,
            };
            if p > 0.0 && self.rework.random() < p {
                let mut e = event(now, EventKind::Rework);
                e.lot_id = Some(self.lots[lot].id.clone());
                e.tool_id = Some(self.tools[tool].id.clone());
                e.step_id = Some(self.step_id(lot));
                e.value = drift.map(|_| p);
                self.events.push(e);
                self.leave_gates(lot, now, |g| g.start >= to);
                let l = &mut self.lots[lot];
                l.windows.retain(|&(start, _, _)| start < to);
                l.step = to;
                self.bottleneck_left(lot, to);
                self.next_step(lot, now);
                return;
            }
        }
        if let Some((end, max_min)) = self.queue_limit[route][step] {
            let l = &mut self.lots[lot];
            l.windows.retain(|&(_, e, _)| e != end);
            l.windows.push((step, end, now + max_min));
        }
        self.lots[lot].step += 1;
        self.next_step(lot, now);
    }

    /// Moves a lot to its current step, skipping sampled steps it does not
    /// run, or ships it after its last step.
    fn next_step(&mut self, lot: usize, now: f64) {
        let steps = &self.routes[self.lots[lot].route].steps;
        while let Some(s) = steps.get(self.lots[lot].step) {
            if s.sampling_probability >= 1.0 || self.sampling.random() < s.sampling_probability {
                break;
            }
            self.lots[lot].step += 1;
        }
        if self.lots[lot].step >= steps.len() {
            self.leave_gates(lot, now, |_| true);
            if self.stocker.is_some() && self.lots[lot].bay != self.stocker {
                self.transport(lot, now); // to the stocker, ships there
            } else {
                self.ship(lot, now);
            }
        } else {
            self.transport(lot, now);
        }
    }

    /// Takes the lot out of the start controls `leaves` picks; each lets in
    /// the first held lot of the highest rank.
    fn leave_gates(&mut self, lot: usize, now: f64, leaves: impl Fn(&Gate) -> bool) {
        if self.lots[lot].gates.is_empty() {
            return;
        }
        let gates = std::mem::take(&mut self.lots[lot].gates);
        let (stay, left): (Vec<usize>, Vec<usize>) = gates.into_iter().partition(|&g| !leaves(&self.gates[g]));
        self.lots[lot].gates = stay;
        for gi in left {
            let lots = &self.lots;
            let g = &mut self.gates[gi];
            g.inside -= 1;
            let Some(top) = g.held.iter().map(|h| lots[h.0].rank).max() else { continue };
            let pos = g.held.iter().position(|h| lots[h.0].rank == top).expect("a held lot has the top rank");
            let (next, group, arrival_t) = g.held.remove(pos);
            g.inside += 1;
            self.lots[next].gates.push(gi);
            self.at(now, Action::Admit { lot: next, group, arrival_t });
        }
    }

    /// Puts a lot into its group's queue, behind every lot of the same or a
    /// higher rank, and starts what can start.
    fn enqueue(&mut self, lot: usize, group: usize, arrival_t: f64, now: f64) {
        let l = &self.lots[lot];
        let mut entry = QueueEntry::new(&*l.id, arrival_t);
        entry.release_t = l.release_t;
        entry.due_t = l.due_t;
        entry.step_process_min = self.routes[l.route].steps[l.step].process_time_min;
        entry.setup.clone_from(&self.routes[l.route].steps[l.step].setup);
        entry.remaining_process_min = self.remaining[l.route][l.step];
        entry.priority = l.rank.1;
        entry.queue_deadline_t = l.windows.iter().filter(|w| w.1 == l.step).map(|w| w.2).fold(f64::INFINITY, f64::min);
        let lots = &self.lots;
        let g = &mut self.groups[group];
        let at = g.queue_lots.iter().position(|&q| lots[q].rank < lots[lot].rank).unwrap_or(g.queue.len());
        g.queue.insert(at, entry);
        g.queue_lots.insert(at, lot);
        self.try_start(group, now);
    }

    /// Counts processed wafers towards counter-based PM plans.
    fn count_wafers(&mut self, tool: usize, wafers: u64) {
        let in_windows = self.input.scenario.pm_window_h.is_some();
        let tl = &mut self.tools[tool];
        tl.wafers_since_window += wafers;
        let mut due = Vec::new();
        for (plan, m) in tl.pm.iter().enumerate() {
            if let Some(every) = m.every_wafers {
                tl.wafers_since_pm[plan] += wafers;
                if !in_windows && tl.wafers_since_pm[plan] >= u64::from(every) {
                    due.push(plan);
                }
            }
        }
        for plan in due {
            if !self.pm_waits(tool, plan) {
                self.pm_due(tool, plan);
            }
        }
    }

    /// Whether a plan that is due may wait (`Maintenance::grace`) for one
    /// that covers it, counted the same way: one that is due already and does
    /// not wait itself, or falls due before the limit.
    fn pm_waits(&self, tool: usize, plan: usize) -> bool {
        let tl = &self.tools[tool];
        let m = &tl.pm[plan];
        if m.grace <= 0.0 {
            return false;
        }
        (0..tl.covers.len()).filter(|&c| tl.covers[c].contains(&plan)).any(|c| {
            if tl.pm_due.contains(&c) {
                return true;
            }
            if let (Some(limit), Some(_)) = (tl.held[plan], tl.pm[c].every_h) {
                return tl.held[c].is_none() && tl.pm_next[c] <= limit;
            }
            let (Some(every), Some(other)) = (m.every_wafers, tl.pm[c].every_wafers) else { return false };
            let (every, other) = (f64::from(every), f64::from(other));
            let (since, since_other) = (tl.wafers_since_pm[plan] as f64, tl.wafers_since_pm[c] as f64);
            if since_other >= other {
                return !self.pm_waits(tool, c);
            }
            // both counters run on together
            other - since_other <= every * (1.0 + m.grace) - since
        })
    }

    /// A time-based plan falls due: it waits for one that covers it, or
    /// starts; so do those that waited for it and cannot wait any longer.
    fn time_pm_due(&mut self, tool: usize, plan: usize, now: f64) {
        let tl = &mut self.tools[tool];
        let m = &tl.pm[plan];
        if m.grace > 0.0 {
            tl.held[plan] = Some(now + m.grace * m.every_h.unwrap_or(0.0) * 60.0);
            if self.pm_waits(tool, plan) {
                let held = &self.tools[tool].held;
                let over: Vec<usize> =
                    (0..held.len()).filter(|&p| held[p].is_some() && !self.pm_waits(tool, p)).collect();
                // all due before one starts, so that one may cover another
                for &p in &over {
                    self.tools[tool].held[p] = None;
                    self.pm_due(tool, p);
                }
                if let Some(&p) = over.first() {
                    self.pm_now(tool, p, now);
                }
                return;
            }
            self.tools[tool].held[plan] = None;
        }
        self.pm_now(tool, plan, now);
    }

    /// A stop for PMs: every tool's plans by hours or wafers due nearer to
    /// this stop than to the next one. The hours go on from when they were due,
    /// so that the mean interval is the plan's.
    fn pm_window(&mut self, now: f64) {
        let window = self.input.scenario.pm_window_h.expect("only scheduled with one") * 60.0;
        self.at(now + window, Action::PmWindow);
        for tool in 0..self.tools.len() {
            let tl = &mut self.tools[tool];
            let wafers = std::mem::take(&mut tl.wafers_since_window);
            let mut due = Vec::new();
            for (plan, m) in tl.pm.iter().enumerate() {
                if let Some(every) = m.every_h {
                    let next = &mut tl.pm_next[plan];
                    if *next < now + 0.5 * window {
                        while *next < now + 0.5 * window {
                            *next += every * 60.0;
                        }
                        due.push(plan);
                    }
                } else if let Some(every) = m.every_wafers
                    && tl.wafers_since_pm[plan] + wafers / 2 >= u64::from(every)
                {
                    due.push(plan);
                }
            }
            for &plan in &due {
                self.pm_due(tool, plan);
            }
            if let Some(&plan) = due.first() {
                self.pm_now(tool, plan, now);
            }
        }
    }

    /// A PM falls due: it starts at once on a free or blocked tool.
    fn pm_now(&mut self, tool: usize, plan: usize, now: f64) {
        self.pm_due(tool, plan);
        let g = &mut self.groups[self.tools[tool].group];
        if let Some(pos) = g.free.iter().position(|&t| t == tool) {
            g.free.remove(pos);
            self.start_pm(tool, now);
        } else if self.unblock(tool) {
            self.start_pm(tool, now);
        }
    }

    /// The tool's process is renewed (ADR 0009): its drift restarts, due
    /// drift-based PMs are done with, and the next ones are scheduled.
    fn renew(&mut self, tool: usize, now: f64) {
        let tl = &mut self.tools[tool];
        tl.renewed_at = now;
        tl.renewals += 1;
        let pm = tl.pm;
        tl.pm_due.retain(|&plan| pm[plan].at_drift.is_none());
        self.schedule_drift_pm(tool, now);
    }

    /// Schedules the tool's drift-based PMs from a renewal at `now`.
    fn schedule_drift_pm(&mut self, tool: usize, now: f64) {
        let tl = &self.tools[tool];
        let Some(drift) = tl.eq.and_then(|e| e.drift.as_ref()) else { return };
        let renewal = tl.renewals;
        let due: Vec<(usize, f64)> = (tl.pm.iter().enumerate())
            .filter_map(|(plan, m)| Some((plan, now + drift.days_to(m.at_drift?) * 1440.0)))
            .filter(|(_, t)| t.is_finite())
            .collect();
        for (plan, t) in due {
            self.at(t, Action::DriftDue { tool, plan, renewal });
        }
    }

    fn pm_due(&mut self, tool: usize, plan: usize) {
        let tl = &mut self.tools[tool];
        if !tl.pm_due.contains(&plan) {
            tl.pm_due.push_back(plan);
        }
    }

    /// Before a PM starts: due plans that another due one covers are left to
    /// it, one that falls due at this very minute included.
    fn drop_covered(&mut self, tool: usize, now: f64) {
        let tl = &self.tools[tool];
        for plan in 0..tl.covers.len() {
            let tl = &self.tools[tool];
            if tl.pm_next[plan] <= now && tl.covers[plan].iter().any(|c| tl.pm_due.contains(c)) {
                self.restart_calendar(tool, plan, now);
                self.pm_due(tool, plan);
            }
        }
        let tl = &mut self.tools[tool];
        let covered: Vec<usize> = tl.pm_due.iter().flat_map(|&p| tl.covers.get(p)).flatten().copied().collect();
        tl.pm_due.retain(|p| !covered.contains(p));
    }

    /// A time-based plan done before its time: its next interval counts from now.
    fn restart_calendar(&mut self, tool: usize, plan: usize, now: f64) {
        if let Some(every) = self.tools[tool].pm[plan].every_h {
            let next = now + every * 60.0;
            self.tools[tool].held[plan] = None;
            self.tools[tool].pm_next[plan] = next;
            if self.input.scenario.pm_window_h.is_none() {
                self.at(next, Action::PmDue { tool, plan });
            }
        }
    }

    /// The plans that join `first` in one stop (`EquipmentType::pm_merge`):
    /// the due ones, and those within the window of falling due that take no
    /// longer than the longest due one (a long PM done early for a short one
    /// costs more tool time than the stop saves).
    fn joining_pms(&mut self, tool: usize, first: usize, now: f64) -> Vec<usize> {
        let mut plans = vec![first];
        let tl = &mut self.tools[tool];
        let Some(merge) = tl.eq.and_then(|e| e.pm_merge.as_ref()) else { return plans };
        plans.extend(tl.pm_due.drain(..));
        let longest = plans.iter().map(|&p| tl.pm[p].duration_h).fold(0.0, f64::max);
        let mut early = Vec::new();
        for (plan, m) in tl.pm.iter().enumerate() {
            if plans.contains(&plan) || m.duration_h > longest {
                continue;
            }
            // the share of its interval left
            let left = match (m.every_h, m.every_wafers) {
                (Some(every), _) => (tl.pm_next[plan] - now) / (every * 60.0),
                // over its interval and not due: it waits for one that covers it
                (_, Some(every)) if tl.wafers_since_pm[plan] >= u64::from(every) => continue,
                (_, Some(every)) => 1.0 - tl.wafers_since_pm[plan] as f64 / f64::from(every),
                _ => continue,
            };
            if left <= merge.window {
                early.push(plan);
            }
        }
        for plan in early {
            plans.push(plan);
            self.restart_calendar(tool, plan, now);
        }
        plans
    }

    /// Starts the oldest due PM on a tool that is neither free nor busy, with
    /// the plans that join it; a maintenance waiting for it runs in it.
    fn start_pm(&mut self, tool: usize, now: f64) {
        self.drop_covered(tool, now);
        let tl = &mut self.tools[tool];
        let first = tl.pm_due.pop_front().expect("a PM is due");
        tl.in_pm = true;
        self.unbind_tool(tool, now);
        let mut plans = self.joining_pms(tool, first, now);
        let tl = &mut self.tools[tool];
        let covered: Vec<usize> = plans.iter().flat_map(|&p| tl.covers.get(p)).flatten().copied().collect();
        plans.retain(|p| !covered.contains(p));
        for plan in covered {
            // its work is done with this stop: it counts from here again
            self.tools[tool].wafers_since_pm[plan] = 0;
            self.restart_calendar(tool, plan, now);
        }
        let tl = &mut self.tools[tool];
        let saved_h = tl.eq.and_then(|e| e.pm_merge.as_ref()).map_or(0.0, |m| m.saved_h);
        // the longest PM in full, the others less what they save
        let (mut hours, mut joined_h, mut share) = (0.0_f64, 0.0_f64, 0.0_f64);
        for (i, &plan) in plans.iter().enumerate() {
            tl.wafers_since_pm[plan] = 0;
            let m = &tl.pm[plan];
            let h = if m.duration_offset_h > 0.0 {
                let rng = tl.pm_rng.get_or_insert_with(|| tool_rng(self.input.scenario.seed, &tl.id, "pm"));
                uniform(rng, m.duration_h, m.duration_offset_h)
            } else {
                m.duration_h
            };
            let r = m.restored_share();
            if i == 0 {
                (hours, share) = (h, r);
            } else {
                joined_h += (h.min(hours) - saved_h).max(0.0);
                hours = hours.max(h);
                share += (1.0 - share) * r;
            }
        }
        hours += joined_h;
        if std::mem::take(&mut tl.maint_with_pm) {
            tl.life += 1;
            tl.renew_at_pm_end = true;
            let mut e = event(now, EventKind::PredictiveMaintenance);
            e.tool_id = Some(tl.id.clone());
            e.value = Some(tl.fail_t - now);
            self.events.push(e);
            hours = hours.max(self.monitoring(tool).maintenance_h);
        }
        let tl = &mut self.tools[tool];
        if tl.renew_at_pm_end {
            tl.age0_h = 0.0;
        } else if share > 0.0 && self.input.scenario.failures && can_fail(tl.eq) {
            // the failure due is cancelled; a new life starts at the PM's end
            // from the age the PM leaves
            tl.life += 1;
            tl.renew_at_pm_end = true;
            tl.age0_h = (1.0 - share) * (tl.age0_h + (now - tl.born_at) / 60.0);
        }
        let end = now + hours * 60.0;
        self.emit_tool_state(now, tool, "PM");
        self.at(end, Action::PmEnd { tool });
    }

    /// A tool that has nothing left to do: it starts a due PM, or turns idle
    /// and takes the next job.
    fn release_tool(&mut self, tool: usize, now: f64) {
        if self.tools[tool].maint_due {
            self.start_maintenance(tool, now);
            return;
        }
        if !self.tools[tool].pm_due.is_empty() {
            self.start_pm(tool, now);
            return;
        }
        if self.port_lots > 0 && self.tools[tool].on_port >= self.port_lots {
            // nowhere to unload a job: it waits for a lot to leave its port
            self.tools[tool].blocked = true;
            self.emit_tool_state(now, tool, "BLOCKED");
            let groups = self.port_deadlock();
            if !groups.is_empty() && self.halt.is_none() {
                self.halt = Some(SimError::PortDeadlock { t_min: now, groups });
            }
            return;
        }
        let gi = self.tools[tool].group;
        self.groups[gi].free.push(tool);
        self.emit_tool_state(now, tool, "IDLE");
        self.try_start(gi, now);
    }

    fn run(&mut self, sink: &mut dyn FnMut(&mut Vec<SimEvent>)) {
        let horizon = self.horizon();
        while let Some(Reverse(Pending { t: now, action, .. })) = self.heap.pop() {
            if now > horizon || self.halt.is_some() {
                break;
            }
            if self.events.len() >= STREAM_CHUNK {
                sink(&mut self.events);
            }
            match action {
                Action::Release { product, n } => {
                    if self.control && (!self.orders.is_empty() || !self.has_room()) {
                        self.orders.push_back((product, n, now));
                    } else {
                        self.release(product, n, now, None);
                    }
                }
                Action::Open => self.admit(now),
                Action::Arrive { lot, group } => {
                    self.expect(lot, None, now);
                    let bay = match self.lots[lot].aim.take() {
                        Some(t) => {
                            self.tools[t].aimed -= 1;
                            self.tool_bay(t)
                        }
                        None => self.groups[group].bay,
                    };
                    if let Some(g) = self.lots[lot].reserved_at.take() {
                        self.groups[g].reserved -= 1;
                    }
                    self.lots[lot].bay = Some(bay);
                    let mut e = event(now, EventKind::MoveEnd);
                    e.lot_id = Some(self.lots[lot].id.clone());
                    e.location = Some(self.bays[bay].clone());
                    e.vehicle_id = self.carrying.remove(&lot).map(|v| self.vehicles[v].id.clone());
                    e.value = self.blocked.remove(&lot);
                    self.events.push(e);
                    let mut e = event(now, EventKind::Queue);
                    e.lot_id = Some(self.lots[lot].id.clone());
                    e.step_id = Some(self.step_id(lot));
                    e.location = Some(self.bays[bay].clone());
                    self.events.push(e);
                    let l = &self.lots[lot];
                    if let Some(gi) = self.gate_at[l.route][l.step] {
                        let g = &mut self.gates[gi];
                        if g.inside >= g.max_lots {
                            g.held.push((lot, group, now));
                            continue;
                        }
                        g.inside += 1;
                        self.lots[lot].gates.push(gi);
                    }
                    self.enqueue(lot, group, now, now);
                }
                Action::Admit { lot, group, arrival_t } => self.enqueue(lot, group, arrival_t, now),
                Action::BatchTimeout { group } => self.try_start(group, now),
                Action::Done { tool, epoch } => {
                    if epoch != self.tools[tool].epoch {
                        continue; // preempted by a failure; a later Done replaces this one
                    }
                    let job = self.tools[tool].job.take().expect("a current Done has a job");
                    let mut wafers = 0u64;
                    for &lot in &job.batch {
                        self.lots[lot].from_tool = Some(tool);
                        if let Some(b) = self.tools[tool].bay {
                            self.lots[lot].bay = Some(b); // it leaves from the tool's own bay
                        }
                        self.emit_lot(now, EventKind::TrackOut, lot, Some(tool), true);
                        wafers += u64::from(self.lots[lot].wafers);
                        self.finish_step(lot, tool, now);
                    }
                    self.count_wafers(tool, wafers);
                    self.release_tool(tool, now);
                }
                Action::Fail { tool, life } if life != self.tools[tool].life => {} // averted by a maintenance
                Action::Fail { tool, .. } if self.tools[tool].in_pm => self.tools[tool].fail_after_pm = true,
                Action::Fail { tool, .. } => {
                    self.tools[tool].maint_due = false; // the repair renews the tool
                    self.tools[tool].maint_with_pm = false;
                    self.tools[tool].down = true;
                    self.unbind_tool(tool, now);
                    let minor = self.sample_ttr_min(tool);
                    let major = self.major_ttr_min(tool, now);
                    let ttr = major.unwrap_or(minor);
                    let mut e = event(now, EventKind::Failure);
                    e.tool_id = Some(self.tools[tool].id.clone());
                    e.state = Some("DOWN".into());
                    e.value = major.map(|m| m / 60.0);
                    self.events.push(e);
                    self.emit_tool_state(now, tool, "DOWN");
                    // preempt: remaining process time resumes after repair
                    if self.scraps(tool, now) {
                        self.scrap_job(tool, now);
                    } else if !self.pause_job(tool, now, ttr) {
                        // an idle tool is free; one whose failure waited for a PM is not
                        if !self.take_free(tool) {
                            self.unblock(tool);
                        }
                    }
                    self.at(now + ttr, Action::Repair { tool });
                }
                Action::Repair { tool } => {
                    self.tools[tool].down = false;
                    self.renew(tool, now);
                    self.restart_clock(tool, now);
                    let mut e = event(now, EventKind::Repair);
                    e.tool_id = Some(self.tools[tool].id.clone());
                    self.events.push(e);
                    if let Some(job) = &self.tools[tool].job {
                        let state = if job.waiting > 0 {
                            "LOAD"
                        } else if job.prod_at > now {
                            "SETUP"
                        } else {
                            "PROD"
                        };
                        self.emit_tool_state(now, tool, state);
                    } else {
                        self.release_tool(tool, now);
                    }
                    self.reborn_unless_pm(tool, now);
                }
                Action::Alarm { tool, life } => {
                    if life == self.tools[tool].life {
                        self.condition_alarm(tool, now, true);
                    }
                }
                Action::Pickup { lot, vehicle, empty } => {
                    let (group, dst) = self.destination(lot);
                    let l = &self.lots[lot];
                    let src = l.bay;
                    let mut e = event(now, EventKind::MoveStart);
                    e.lot_id = Some(l.id.clone());
                    e.location = Some(self.place(src));
                    e.vehicle_id = Some(self.vehicles[vehicle].id.clone());
                    e.value = Some(empty);
                    self.events.push(e);
                    let dt = self.move_draw(src, dst) + self.outward_min(lot);
                    self.vehicles[vehicle].at = Some(dst);
                    self.carrying.insert(lot, vehicle);
                    let arrive = self.arrival(lot, group);
                    self.at(now + dt, arrive);
                    self.at(now + dt, Action::VehicleFree { vehicle });
                }
                Action::Store { lot } => {
                    self.lots[lot].bay = self.stocker;
                    let mut e = event(now, EventKind::MoveEnd);
                    e.lot_id = Some(self.lots[lot].id.clone());
                    e.location = self.stocker.map(|b| self.bays[b].clone());
                    e.vehicle_id = self.carrying.remove(&lot).map(|v| self.vehicles[v].id.clone());
                    e.value = self.blocked.remove(&lot);
                    self.events.push(e);
                    self.ship(lot, now);
                }
                Action::Park { lot } => {
                    let stocker = self.lots[lot].park.take().expect("a parking lot has a stocker");
                    self.lots[lot].bay = Some(stocker);
                    let mut e = event(now, EventKind::MoveEnd);
                    e.lot_id = Some(self.lots[lot].id.clone());
                    e.location = Some(self.bays[stocker].clone());
                    e.vehicle_id = self.carrying.remove(&lot).map(|v| self.vehicles[v].id.clone());
                    e.value = self.blocked.remove(&lot);
                    self.events.push(e);
                    let end = self.crane(lot, now);
                    if end > now {
                        self.at(end, Action::Stored { lot });
                    } else {
                        self.stored(lot, now);
                    }
                }
                Action::Stored { lot } => self.stored(lot, now),
                Action::Retrieved { lot, since } => self.retrieved(lot, since, now),
                Action::Hop { vehicle } => self.hop(vehicle, now),
                Action::Unhold { edge } => self.unhold(edge, now),
                Action::Carry { vehicle, lot } => {
                    self.carrying.insert(lot, vehicle);
                    let src = self.lots[lot].bay;
                    let (_, dst) = self.destination(lot);
                    self.start_trip(vehicle, src, Some(dst), TripEnd::Deliver(lot), now);
                }
                Action::VehicleFree { vehicle } => {
                    self.vehicles[vehicle].busy = false;
                    self.dispatch_vehicles(now);
                }
                Action::FalseAlarm { tool } => {
                    self.schedule_false_alarm(tool, now);
                    let tl = &self.tools[tool];
                    // only a running tool raises one, and none while a maintenance is pending
                    if !tl.down && !tl.in_pm && !tl.maint_due && !tl.maint_with_pm && !tl.deferred {
                        self.condition_alarm(tool, now, false);
                    }
                }
                Action::Reask { tool, life, since } => {
                    let tl = &mut self.tools[tool];
                    tl.deferred = false;
                    if life == tl.life && !tl.down && !tl.maint_due && !tl.maint_with_pm {
                        self.ask_policy(tool, now, since);
                    }
                }
                Action::MaintEnd { tool } => {
                    self.tools[tool].in_pm = false;
                    self.renew(tool, now);
                    self.restart_clock(tool, now);
                    if let Some(job) = &self.tools[tool].job {
                        // a job paused by the maintenance resumes
                        let state = if job.waiting > 0 {
                            "LOAD"
                        } else if job.prod_at > now {
                            "SETUP"
                        } else {
                            "PROD"
                        };
                        self.emit_tool_state(now, tool, state);
                    } else {
                        self.release_tool(tool, now);
                    }
                    self.reborn_unless_pm(tool, now);
                }
                Action::PmDue { tool, plan } => {
                    if self.tools[tool].pm_next[plan] != now {
                        continue; // done early with another PM (pm_merge, covers)
                    }
                    let every = self.tools[tool].pm[plan].every_h.expect("only time-based plans are scheduled");
                    self.tools[tool].pm_next[plan] = now + every * 60.0;
                    self.at(now + every * 60.0, Action::PmDue { tool, plan });
                    self.time_pm_due(tool, plan, now);
                }
                Action::PmWindow => self.pm_window(now),
                Action::DriftDue { tool, plan, renewal } => {
                    if renewal == self.tools[tool].renewals {
                        self.pm_now(tool, plan, now);
                    }
                }
                Action::Delivered { lot } => self.delivered(lot, now),
                Action::IbHop { bay, vehicle } => self.ib_hop(bay, vehicle, now),
                Action::IbUnhold { edge } => self.ib_unhold(edge, now),
                Action::IbCarry { bay, vehicle } => self.ib_carry(bay, vehicle, now),
                Action::IntrabayDone { bay, vehicle, lot, tool, inward } => {
                    self.ib[bay][vehicle].busy = false;
                    if inward {
                        self.at_tool(tool, now, 0.0);
                    } else {
                        self.lots[lot].from_tool = None;
                        self.transport(lot, now);
                    }
                    self.dispatch_ib(bay, now);
                }
                Action::SetupDone { tool, epoch } => {
                    if epoch == self.tools[tool].epoch {
                        self.emit_tool_state(now, tool, "PROD");
                    }
                }
                Action::PmEnd { tool } => {
                    self.tools[tool].in_pm = false;
                    self.renew(tool, now);
                    // the clock restarts before a PM due next can start and
                    // take its share off the age this one left
                    if std::mem::take(&mut self.tools[tool].renew_at_pm_end) {
                        let age = self.tools[tool].age0_h;
                        self.reborn(tool, now, age);
                    }
                    if std::mem::take(&mut self.tools[tool].fail_after_pm) {
                        let life = self.tools[tool].life;
                        self.at(now, Action::Fail { tool, life });
                    } else {
                        self.release_tool(tool, now);
                    }
                }
            }
        }
    }
}

/// The bottleneck for workload release: the group of the highest planned
/// utilization; without plans, of the most expected minutes per tool a month
/// (rework loops by their visits). The first of equals.
fn bottleneck(sim: &Sim, products: &[ProductSpec]) -> usize {
    let planned: Vec<Option<f64>> = sim.groups.iter().map(|g| g.tg.utilization_planned).collect();
    let load: Vec<f64> = if planned.iter().all(Option::is_some) {
        planned.into_iter().flatten().collect()
    } else {
        let mut min = vec![0.0; sim.groups.len()];
        for (pi, p) in products.iter().enumerate() {
            let ri = sim.product_route[pi];
            let lots = p.wafer_starts_per_month / f64::from(p.lot_size);
            for ((s, v), &g) in sim.routes[ri].steps.iter().zip(sim.routes[ri].visits()).zip(&sim.step_groups[ri]) {
                min[g] += lots * v * s.expected_min() / f64::from(s.batch_size_lots.max(1));
            }
        }
        min.iter().zip(&sim.members).map(|(m, tools)| m / tools.len().max(1) as f64).collect()
    };
    let mut best = 0;
    for (g, &l) in load.iter().enumerate() {
        if l > load[best] {
            best = g;
        }
    }
    best
}

#[cfg(test)]
mod deadlock_tests {
    use super::stuck_vehicles;

    #[test]
    fn a_circle_of_waiting_vehicles_is_stuck() {
        // vehicles 0..3 on edges 0..3 of a ring, each waiting for the next edge
        let on = [Some(0), Some(1), Some(2)];
        assert_eq!(stuck_vehicles(&on, &[Some(1), Some(2), Some(0)]), [0, 1, 2]);
        // vehicle 2 still drives: it frees edge 2, then 1 can go, then 0
        assert!(stuck_vehicles(&on, &[Some(1), Some(2), None]).is_empty());
        // a vehicle waiting behind the circle is stuck with it; one off the rail is not
        let on = [Some(0), Some(1), Some(3), None];
        assert_eq!(stuck_vehicles(&on, &[Some(1), Some(0), Some(0), None]), [0, 1, 2]);
    }
}
