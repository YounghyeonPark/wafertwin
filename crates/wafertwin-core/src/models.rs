//! Canonical data model shared by every wafertwin module.
//!
//! Modules talk to each other only through these types. Keep changes
//! backwards compatible and bump [`SCHEMA_VERSION`] (semver) when they are not.
//! Every type rejects unknown fields; value constraints are checked by
//! [`Validate`].

use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::validate::{Checker, Issue, Validate};

/// Version of the canonical schema (semver). Must match the Python reference.
pub const SCHEMA_VERSION: &str = "0.60.0";

/// A string-valued enum with the exact wire names of the Python `Literal`.
macro_rules! string_enum {
    ($(#[$meta:meta])* $name:ident { $($(#[$vmeta:meta])* $variant:ident = $wire:literal),+ $(,)? }) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
        pub enum $name {
            $($(#[$vmeta])* #[serde(rename = $wire)] $variant),+
        }

        impl $name {
            /// Every variant, in declaration order.
            pub const ALL: &'static [Self] = &[$(Self::$variant),+];

            /// The wire name.
            pub const fn as_str(self) -> &'static str {
                match self { $(Self::$variant => $wire),+ }
            }
        }

        impl std::fmt::Display for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(self.as_str())
            }
        }

        impl std::str::FromStr for $name {
            type Err = String;
            fn from_str(s: &str) -> Result<Self, Self::Err> {
                match s {
                    $($wire => Ok(Self::$variant),)+
                    _ => Err(format!(concat!("unknown ", stringify!($name), " {:?}"), s)),
                }
            }
        }
    };
}

string_enum! {
    /// State of a tool.
    ToolState {
        /// Waiting for work.
        Idle = "IDLE",
        /// Processing.
        Prod = "PROD",
        /// Broken down.
        Down = "DOWN",
        /// Being set up.
        Setup = "SETUP",
        /// Preventive maintenance.
        Pm = "PM",
    }
}

string_enum! {
    /// Distribution of time to failure.
    #[derive(Default)]
    FailureDist {
        /// Constant failure rate.
        #[default]
        Exponential = "exponential",
        /// Shape `weibull_shape`; > 1 means wear-out.
        Weibull = "weibull",
    }
}

string_enum! {
    /// Distribution of time to repair.
    #[derive(Default)]
    RepairDist {
        /// Exponential with mean `mttr_h`.
        Exponential = "exponential",
        /// Lognormal with mean `mttr_h` and CV `repair_cv`.
        #[default]
        Lognormal = "lognormal",
        /// Always `mttr_h`.
        Fixed = "fixed",
    }
}

string_enum! {
    /// How a product's lots are released.
    #[derive(Default)]
    ReleaseDist {
        /// At a steady interval.
        #[default]
        Constant = "constant",
        /// Exponential intervals with the same mean (a Poisson stream).
        Exponential = "exponential",
    }
}

fn is_constant(d: &ReleaseDist) -> bool {
    *d == ReleaseDist::Constant
}

string_enum! {
    /// Which way a bay's front (its AMHS side, where its port is) faces.
    #[derive(Default)]
    Facing {
        /// Towards lower y: the front is the bay's edge at `y_m`.
        #[default]
        South = "south",
        /// Towards higher y: the front is the bay's edge at `y_m + length_m`.
        North = "north",
    }
}

fn is_south(f: &Facing) -> bool {
    *f == Facing::South
}

string_enum! {
    /// When a batch tool starts a batch that is not full.
    #[derive(Default)]
    BatchPolicy {
        /// When the oldest waiting lot has waited `max_batch_wait_min`.
        #[default]
        MaxWait = "max_wait",
        /// As `max_wait`, but at once unless waiting for lots due at the
        /// group before then takes fewer tool minutes per lot: `(wait +
        /// process time) / lots` below `process time / lots now`. Due: lots
        /// on their way there and lots in process whose next step is there,
        /// at their move's or job's end plus the travel time.
        LookAhead = "look_ahead",
    }
}

fn is_max_wait(p: &BatchPolicy) -> bool {
    *p == BatchPolicy::MaxWait
}

string_enum! {
    /// Role of an AMHS node.
    #[derive(Default)]
    NodeKind {
        /// A tool's load port.
        Port = "port",
        /// A rail junction.
        #[default]
        Junction = "junction",
        /// A stocker.
        Stocker = "stocker",
    }
}

string_enum! {
    /// Where an event or reading came from.
    #[derive(Default)]
    Source {
        /// The simulator.
        #[default]
        Sim = "sim",
        /// A real fab.
        Live = "live",
    }
}

string_enum! {
    // non_exhaustive: new kinds come in minor versions
    /// Kind of a [`SimEvent`].
    #[non_exhaustive]
    EventKind {
        /// A lot enters the line.
        LotRelease = "lot_release",
        /// A lot joins a tool group's queue.
        Queue = "queue",
        /// A lot starts processing.
        TrackIn = "track_in",
        /// A lot finishes processing.
        TrackOut = "track_out",
        /// A lot is loaded onto a vehicle and starts moving.
        MoveStart = "move_start",
        /// A lot asks for a vehicle (with vehicle contention); `move_start` follows once one has fetched it.
        MoveRequest = "move_request",
        /// A lot arrives.
        MoveEnd = "move_end",
        /// A tool changes state.
        ToolState = "tool_state",
        /// A lot leaves the line.
        LotShip = "lot_ship",
        /// A failure during processing scraps a lot, which leaves the line (`EquipmentType::scrap_on_failure`); `value` = its wafers.
        LotScrap = "lot_scrap",
        /// A tool breaks down; `value` (only of a major failure, `EquipmentType::major_failure`) = hours its repair takes.
        Failure = "failure",
        /// A tool is repaired.
        Repair = "repair",
        /// A sensor breaks a limit.
        Alarm = "alarm",
        /// A lot is sent back to an earlier step after the step it tracked out of.
        Rework = "rework",
        /// A lot tracks in after its critical queue time ran out.
        QueueTimeViolation = "queue_time_violation",
        /// Condition monitoring warns of a coming failure (`EquipmentType::monitoring`); without `value` a false alarm.
        ConditionAlarm = "condition_alarm",
        /// A maintenance after a condition alarm starts; it averts the failure.
        PredictiveMaintenance = "predictive_maintenance",
        /// A lot whose bay is full is put into a stocker (`Scenario::bay_buffer`); `location` = the stocker.
        Store = "store",
        /// A stored lot leaves its stocker for its bay; `value` = minutes it was stored.
        Retrieve = "retrieve",
        /// A bay's own vehicle takes a lot between the bay's port and a tool's load port (`Scenario::intrabay_vehicles`); `location` = the bay, `value` = minutes the lot waited for it.
        IntrabayMove = "intrabay_move",
        /// With intrabay blocking (`Scenario::intrabay_blocking`) a bay's own vehicle has brought its lot to the ride's end (unloading follows); `value` = minutes it waited on the rail for the vehicles ahead on this ride.
        IntrabayArrive = "intrabay_arrive",
    }
}

/// serde `default = "..."` needs a function per value.
macro_rules! defaults {
    ($($name:ident: $ty:ty = $value:expr;)+) => {
        $(fn $name() -> $ty { $value })+
    };
}

defaults! {
    d_lot_size: u32 = 25;
    d_bay_width: f64 = 6.0;
    d_aisle_width: f64 = 3.0;
    d_one_u32: u32 = 1;
    d_drift_states: Vec<String> = vec!["PROD".into(), "IDLE".into()];
    d_height: f64 = 2.5;
    d_weibull_shape: f64 = 1.5;
    d_repair_cv: f64 = 0.5;
    d_degradation_window: f64 = 12.0;
    d_dispatch_rule: String = "fifo".into();
    d_due_flow_factor: f64 = 3.0;
    d_vehicle_speed: f64 = 3.0;
    d_vehicles: u32 = 10;
    d_horizon: f64 = 24.0 * 7.0;
    d_max_batch_wait: f64 = 60.0;
    d_true: bool = true;
    d_sensor_period: f64 = 5.0;
    d_one_f64: f64 = 1.0;
}

fn is_one(x: &f64) -> bool {
    *x == 1.0
}

fn is_one_u32(x: &u32) -> bool {
    *x == 1
}

fn is_zero_f64(x: &f64) -> bool {
    *x == 0.0
}

fn is_zero(x: &u32) -> bool {
    *x == 0
}

fn is_false(x: &bool) -> bool {
    !*x
}

// ---------------------------------------------------------------- inputs (M1)

/// What the customer wants to build.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct ProductSpec {
    /// Product id.
    pub id: String,
    /// Display name.
    pub name: String,
    /// Route the product follows.
    pub route_id: String,
    /// Target WSPM
    #[schemars(extend("exclusiveMinimum" = 0))]
    pub wafer_starts_per_month: f64,
    /// Wafers per lot
    #[serde(default = "d_lot_size")]
    #[schemars(range(min = 1))]
    pub lot_size: u32,
    /// Due date of a lot = release + this x the route's raw process time (EDD and critical-ratio dispatching)
    #[serde(default = "d_due_flow_factor")]
    #[schemars(extend("exclusiveMinimum" = 0))]
    pub due_flow_factor: f64,
    /// Dispatch priority of its lots: a tool group runs lots of the highest priority first, by its dispatch rule among them
    #[serde(default, skip_serializing_if = "is_zero")]
    #[schemars(extend("default" = 0))]
    pub priority: u32,
    /// Super hot lots: they go before every other lot, never wait for a batch, and hold a free tool at their next step while in transit
    #[serde(default, skip_serializing_if = "is_false")]
    #[schemars(extend("default" = false))]
    pub super_hot: bool,
    /// How lots are released: at a steady interval, or with exponential intervals of the same mean
    #[serde(default, skip_serializing_if = "is_constant")]
    #[schemars(extend("default" = "constant"))]
    pub release_dist: ReleaseDist,
}

impl Validate for ProductSpec {
    fn check(&self, path: &str, issues: &mut Vec<Issue>) {
        Checker::new(path, issues)
            .gt("wafer_starts_per_month", self.wafer_starts_per_month, 0.0)
            .gt("lot_size", f64::from(self.lot_size), 0.0)
            .gt("due_flow_factor", self.due_flow_factor, 0.0);
    }
}

/// Building / cleanroom envelope the line must fit into (metres).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct SiteSpec {
    /// Site id.
    pub id: String,
    /// Cleanroom width.
    #[schemars(extend("exclusiveMinimum" = 0))]
    pub cleanroom_width_m: f64,
    /// Cleanroom length.
    #[schemars(extend("exclusiveMinimum" = 0))]
    pub cleanroom_length_m: f64,
    /// Width of one bay.
    #[serde(default = "d_bay_width")]
    #[schemars(extend("exclusiveMinimum" = 0))]
    pub bay_width_m: f64,
    /// Width of the aisle between bays.
    #[serde(default = "d_aisle_width")]
    #[schemars(extend("exclusiveMinimum" = 0))]
    pub aisle_width_m: f64,
}

impl Validate for SiteSpec {
    fn check(&self, path: &str, issues: &mut Vec<Issue>) {
        Checker::new(path, issues)
            .gt("cleanroom_width_m", self.cleanroom_width_m, 0.0)
            .gt("cleanroom_length_m", self.cleanroom_length_m, 0.0)
            .gt("bay_width_m", self.bay_width_m, 0.0)
            .gt("aisle_width_m", self.aisle_width_m, 0.0);
    }
}

// ----------------------------------------------------------- process (M2)

/// One step of a route.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct Step {
    /// Step id.
    pub id: String,
    /// Display name.
    pub name: String,
    /// ToolGroup / EquipmentType id that runs this step
    pub tool_group: String,
    /// Minutes per batch (the mean when process_time_offset_min is set)
    #[schemars(extend("exclusiveMinimum" = 0))]
    pub process_time_min: f64,
    /// Random process times: each job takes a uniform time within process_time_min +/- this
    #[serde(default, skip_serializing_if = "is_zero_f64")]
    #[schemars(range(min = 0.0), extend("default" = 0.0))]
    pub process_time_offset_min: f64,
    /// Lots per batch.
    #[serde(default = "d_one_u32")]
    #[schemars(range(min = 1))]
    pub batch_size_lots: u32,
    /// Recipe the tool runs for this step
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recipe_id: Option<String>,
    /// Share of lots that run this step (sampling, e.g. metrology); the others skip it
    #[serde(default = "d_one_f64", skip_serializing_if = "is_one")]
    #[schemars(extend("exclusiveMinimum" = 0, "maximum" = 1, "default" = 1.0))]
    pub sampling_probability: f64,
    /// Setup state a tool needs for this step (e.g. a reticle or an implant species); a tool in another state is set up first
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub setup: Option<String>,
    /// Minutes to set a tool up for this step
    #[serde(default, skip_serializing_if = "is_zero_f64")]
    #[schemars(range(min = 0.0), extend("default" = 0.0))]
    pub setup_min: f64,
    /// Set up before every job, even on a tool already in this setup state
    #[serde(default, skip_serializing_if = "is_false")]
    #[schemars(extend("default" = false))]
    pub setup_always: bool,
    /// Share of lots sent back for rework after this step
    #[serde(default, skip_serializing_if = "is_zero_f64")]
    #[schemars(range(min = 0.0), extend("exclusiveMaximum" = 1, "default" = 0.0))]
    pub rework_probability: f64,
    /// Step a reworked lot goes back to: this step or an earlier one of the route
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rework_to: Option<String>,
    /// Critical queue time from this step's track-out to a later step's track-in
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub queue_time_limit: Option<QueueTimeLimit>,
    /// LTL dedication: run on the tool that ran this earlier step of the route (same tool group); a lot that skipped it runs on any tool
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dedicated_to: Option<String>,
}

/// A critical queue time: a lot that tracks out of the step holding it must
/// track in at `to_step` within `max_min`, else the simulator records a
/// `queue_time_violation`. With `max_lots` the simulator also controls the
/// window's start.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct QueueTimeLimit {
    /// Step that ends the window: a later step of the same route
    pub to_step: String,
    /// Longest allowed time in minutes
    #[schemars(extend("exclusiveMinimum" = 0))]
    pub max_min: f64,
    /// Start control: at most this many lots between joining the queue of the step holding the limit and tracking in at `to_step`; later lots wait in front of that queue, before the window opens
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1))]
    pub max_lots: Option<u32>,
}

impl Validate for QueueTimeLimit {
    fn check(&self, path: &str, issues: &mut Vec<Issue>) {
        Checker::new(path, issues).gt("max_min", self.max_min, 0.0).gt_opt(
            "max_lots",
            self.max_lots.map(f64::from),
            0.0,
        );
    }
}

impl Step {
    /// Expected minutes per batch: `process_time_min` x `sampling_probability`.
    pub fn expected_min(&self) -> f64 {
        self.process_time_min * self.sampling_probability
    }
}

impl Validate for Step {
    fn check(&self, path: &str, issues: &mut Vec<Issue>) {
        Checker::new(path, issues)
            .gt("process_time_min", self.process_time_min, 0.0)
            .gt("batch_size_lots", f64::from(self.batch_size_lots), 0.0)
            .gt("sampling_probability", self.sampling_probability, 0.0)
            .le("sampling_probability", self.sampling_probability, 1.0)
            .ge("process_time_offset_min", self.process_time_offset_min, 0.0)
            .ge("setup_min", self.setup_min, 0.0)
            .ge("rework_probability", self.rework_probability, 0.0)
            .lt("rework_probability", self.rework_probability, 1.0);
        if self.process_time_offset_min > 0.0 {
            // times stay positive
            Checker::new(path, issues).lt(
                "process_time_offset_min",
                self.process_time_offset_min,
                self.process_time_min,
            );
        }
        if self.setup.is_none() && (self.setup_min > 0.0 || self.setup_always) {
            Checker::new(path, issues).fail("setup", "setup_min and setup_always need a setup state".into());
        }
        if self.rework_probability > 0.0 && self.rework_to.is_none() {
            Checker::new(path, issues).fail("rework_to", "rework_probability needs rework_to".into());
        }
        if let Some(q) = &self.queue_time_limit {
            q.check(&format!("{path}.queue_time_limit"), issues);
        }
    }
}

/// One phase of a recipe, e.g. stabilise, main etch, over-etch.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct RecipePhase {
    /// Phase name.
    pub name: String,
    /// Relative length; phases are scaled to the step's process time
    #[schemars(extend("exclusiveMinimum" = 0))]
    pub duration: f64,
    /// Sensor id -> target value during this phase
    #[serde(default)]
    pub setpoints: BTreeMap<String, f64>,
    /// Sensor id -> allowed +/- deviation from the setpoint (FDC band)
    #[serde(default)]
    pub tolerance: BTreeMap<String, f64>,
}

impl Validate for RecipePhase {
    fn check(&self, path: &str, issues: &mut Vec<Issue>) {
        Checker::new(path, issues).gt("duration", self.duration, 0.0);
    }
}

/// Process settings for one equipment type. Sensors not set here keep their `level['PROD']`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct Recipe {
    /// Recipe id.
    pub id: String,
    /// Equipment type the recipe runs on.
    pub equipment_type: String,
    /// Phases in order.
    #[schemars(length(min = 1))]
    pub phases: Vec<RecipePhase>,
    /// Minutes per job whatever its wafers; with it or wafer_time_min the simulator times the steps running this recipe
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0))]
    pub time_min: Option<f64>,
    /// Minutes per wafer of the job (all lots of a batch)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0.0))]
    pub wafer_time_min: Option<f64>,
}

impl Validate for Recipe {
    fn check(&self, path: &str, issues: &mut Vec<Issue>) {
        let mut c = Checker::new(path, issues);
        c.min_len("phases", &self.phases, 1)
            .each("phases", &self.phases)
            .ge_opt("time_min", self.time_min, 0.0)
            .ge_opt("wafer_time_min", self.wafer_time_min, 0.0);
        if self.job_min(1).is_some_and(|m| m <= 0.0) {
            c.fail("time_min", "time_min + wafer_time_min must be positive".into());
        }
    }
}

impl Recipe {
    /// Minutes of a job of `wafers` wafers: `time_min` + `wafer_time_min` x
    /// wafers; `None` when the recipe sets no time.
    pub fn job_min(&self, wafers: u32) -> Option<f64> {
        if self.time_min.is_none() && self.wafer_time_min.is_none() {
            return None;
        }
        Some(self.time_min.unwrap_or(0.0) + self.wafer_time_min.unwrap_or(0.0) * f64::from(wafers))
    }
}

/// The ordered steps a product goes through.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct Route {
    /// Route id.
    pub id: String,
    /// Steps in order.
    pub steps: Vec<Step>,
}

impl Validate for Route {
    fn check(&self, path: &str, issues: &mut Vec<Issue>) {
        Checker::new(path, issues).each("steps", &self.steps);
        let at = |id: &str| self.steps.iter().position(|s| s.id == id);
        for (i, s) in self.steps.iter().enumerate() {
            let mut c = Checker::new(path, issues);
            if let Some(to) = &s.rework_to {
                if !at(to).is_some_and(|k| k <= i) {
                    c.fail(&format!("steps[{i}].rework_to"), format!("{to:?} is not this step or an earlier one"));
                }
            }
            if let Some(d) = &s.dedicated_to {
                if !at(d).is_some_and(|k| k < i && self.steps[k].tool_group == s.tool_group) {
                    c.fail(
                        &format!("steps[{i}].dedicated_to"),
                        format!("{d:?} is not an earlier step of tool group {:?}", s.tool_group),
                    );
                }
            }
            if let Some(q) = &s.queue_time_limit {
                if !at(&q.to_step).is_some_and(|k| k > i) {
                    c.fail(
                        &format!("steps[{i}].queue_time_limit.to_step"),
                        format!("{:?} is not a later step", q.to_step),
                    );
                }
            }
        }
    }
}

impl Route {
    /// Expected runs of each step per lot: rework sends a lot back from step
    /// k to step j with probability p, so steps j..=k run 1 / (1 - p) times
    /// as often (loops multiply). All 1.0 without rework.
    pub fn visits(&self) -> Vec<f64> {
        let mut v = vec![1.0; self.steps.len()];
        for (k, s) in self.steps.iter().enumerate() {
            let Some(to) = s.rework_to.as_deref().filter(|_| s.rework_probability > 0.0) else { continue };
            if let Some(j) = self.steps[..=k].iter().position(|t| t.id == to) {
                for x in &mut v[j..=k] {
                    *x /= 1.0 - s.rework_probability;
                }
            }
        }
        v
    }
}

// --------------------------------------------------------- equipment (M3)

/// One sensor designed into an equipment type.
///
/// target = recipe setpoint while processing (else `level[state]`)
///          + precursor drift in the `degradation_window_h` before a failure
/// value  = gain * first-order-response(target) + offset + noise
///
/// `gain` and `offset` make each tool of the type a little different
/// (`tool_gain_std`, `tool_offset_std`, plus any `ToolSetting`);
/// `time_constant_min` makes the value follow setpoint changes gradually.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct SensorSpec {
    /// Sensor id.
    pub id: String,
    /// Display name.
    pub name: String,
    /// Unit of the value.
    pub unit: String,
    /// Steady value per tool state; 'IDLE' is the fallback
    pub level: BTreeMap<String, f64>,
    /// Measurement noise (standard deviation).
    #[serde(default)]
    #[schemars(range(min = 0))]
    pub noise_std: f64,
    /// Change reached at the moment of failure
    #[serde(default)]
    pub drift_to_failure: f64,
    /// States in which the precursor drift shows and limits are checked
    #[serde(default = "d_drift_states")]
    pub drift_states: Vec<String>,
    /// Lower alarm limit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub low_limit: Option<f64>,
    /// Upper alarm limit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub high_limit: Option<f64>,
    /// Sampling period; default from Scenario
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(extend("exclusiveMinimum" = 0))]
    pub period_min: Option<f64>,
    /// Tool-to-tool offset spread (same unit)
    #[serde(default)]
    #[schemars(range(min = 0))]
    pub tool_offset_std: f64,
    /// Tool-to-tool gain spread (0.01 = 1 %)
    #[serde(default)]
    #[schemars(range(min = 0))]
    pub tool_gain_std: f64,
    /// First-order response to setpoint changes
    #[serde(default)]
    #[schemars(range(min = 0))]
    pub time_constant_min: f64,
    /// Ageing: change of the value per day since the tool's last PM or repair, in the drift states (not a failure precursor)
    #[serde(default, skip_serializing_if = "is_zero_f64")]
    #[schemars(extend("default" = 0.0))]
    pub aging_per_day: f64,
    /// Faults of the sensor itself: readings labelled `sensor_fault` while one lasts
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fault: Option<SensorFault>,
    /// Run-to-run control of the process this sensor measures: corrections that cancel slow deviations (and part of the failure precursors)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub apc: Option<Apc>,
}

/// Run-to-run control (APC) of the process a sensor measures: an EWMA
/// controller. After each job (a stretch of `PROD`) the tool's correction
/// moves by `weight` x the job's mean deviation of the settled, sound
/// readings from their targets; readings in the drift states show the
/// corrected process. A PM or a repair resets the correction.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct Apc {
    /// Weight of the last job's deviation (EWMA lambda)
    #[schemars(extend("exclusiveMinimum" = 0, "maximum" = 1))]
    pub weight: f64,
    /// Largest correction either way (same unit); none: unlimited
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(extend("exclusiveMinimum" = 0))]
    pub max_correction: Option<f64>,
    /// An alarm when the correction reaches this size either way (sensor id {sensor}:apc, value = the correction): the controller's effort watched instead of the corrected readings; once until the next PM or repair
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(extend("exclusiveMinimum" = 0))]
    pub alarm_correction: Option<f64>,
    /// With alarm_correction: the correction after this many jobs from the start or a PM or repair is the tool's baseline, and the alarm watches the change from it (value = the change), so a tool's own offset raises none
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(extend("minimum" = 1))]
    pub baseline_jobs: Option<u32>,
}

impl Validate for Apc {
    fn check(&self, path: &str, issues: &mut Vec<Issue>) {
        Checker::new(path, issues)
            .gt("weight", self.weight, 0.0)
            .le("weight", self.weight, 1.0)
            .gt_opt("max_correction", self.max_correction, 0.0)
            .gt_opt("alarm_correction", self.alarm_correction, 0.0);
        let mut c = Checker::new(path, issues);
        if self.baseline_jobs == Some(0) {
            c.fail("baseline_jobs", "must be at least 1".into());
        }
        if self.baseline_jobs.is_some() && self.alarm_correction.is_none() {
            c.fail("baseline_jobs", "baseline_jobs needs alarm_correction".into());
        }
    }
}

impl Validate for SensorSpec {
    fn check(&self, path: &str, issues: &mut Vec<Issue>) {
        Checker::new(path, issues)
            .ge("noise_std", self.noise_std, 0.0)
            .gt_opt("period_min", self.period_min, 0.0)
            .ge("tool_offset_std", self.tool_offset_std, 0.0)
            .ge("tool_gain_std", self.tool_gain_std, 0.0)
            .ge("time_constant_min", self.time_constant_min, 0.0);
        if let Some(f) = &self.fault {
            f.check(&format!("{path}.fault"), issues);
        }
        if let Some(a) = &self.apc {
            a.check(&format!("{path}.apc"), issues);
        }
    }
}

string_enum! {
    /// How a faulty sensor reads.
    #[derive(Default)]
    SensorFaultKind {
        /// Holds the last reading before the fault.
        #[default]
        Stuck = "stuck",
        /// Reads `offset` away from the true value.
        Offset = "offset",
        /// Reads with `noise_std` more noise (a noise burst).
        Noise = "noise",
        /// Gives no readings (a dropout).
        Dropout = "dropout",
    }
}

/// Random faults of a sensor (not of the tool): they start at exponential
/// intervals, `per_week` on average per tool, and last `duration_h`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct SensorFault {
    /// Faults per week and tool, on average
    #[schemars(extend("exclusiveMinimum" = 0))]
    pub per_week: f64,
    /// Hours a fault lasts
    #[schemars(extend("exclusiveMinimum" = 0))]
    pub duration_h: f64,
    /// How the sensor reads during a fault.
    #[serde(default)]
    pub kind: SensorFaultKind,
    /// Error of an `offset` fault (same unit)
    #[serde(default, skip_serializing_if = "is_zero_f64")]
    #[schemars(extend("default" = 0.0))]
    pub offset: f64,
    /// Added noise (standard deviation) of a `noise` fault
    #[serde(default, skip_serializing_if = "is_zero_f64")]
    #[schemars(range(min = 0.0), extend("default" = 0.0))]
    pub noise_std: f64,
    /// Name of a common cause (a shared module, cable or power supply): the sensors of a tool whose faults name it fail together, each in its own kind; they need the same per_week and duration_h
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub common: Option<String>,
}

impl Validate for SensorFault {
    fn check(&self, path: &str, issues: &mut Vec<Issue>) {
        Checker::new(path, issues).gt("per_week", self.per_week, 0.0).gt("duration_h", self.duration_h, 0.0);
        if self.kind == SensorFaultKind::Offset && self.offset == 0.0 {
            Checker::new(path, issues).fail("offset", "an offset fault needs a non-zero offset".into());
        }
        Checker::new(path, issues).ge("noise_std", self.noise_std, 0.0);
        if self.kind == SensorFaultKind::Noise && self.noise_std <= 0.0 {
            Checker::new(path, issues).fail("noise_std", "a noise fault needs a positive noise_std".into());
        }
    }
}

/// Settings of one physical tool from a point in time (calibration, matching, a setpoint change).
///
/// Several entries for the same tool form its setting history; the latest
/// `from_h` at or before a sample applies.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct ToolSetting {
    /// The physical tool.
    pub tool_id: String,
    /// Effective from this simulation hour
    #[serde(default)]
    #[schemars(range(min = 0))]
    pub from_h: f64,
    /// Sensor id -> added offset
    #[serde(default)]
    pub offsets: BTreeMap<String, f64>,
    /// Sensor id -> multiplier
    #[serde(default)]
    pub gains: BTreeMap<String, f64>,
    /// Free text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

impl Validate for ToolSetting {
    fn check(&self, path: &str, issues: &mut Vec<Issue>) {
        Checker::new(path, issues).ge("from_h", self.from_h, 0.0);
    }
}

/// A kind of tool: footprint, reliability, sensors and asset links.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct EquipmentType {
    /// Equipment type id.
    pub id: String,
    /// Display name.
    pub name: String,
    /// (width, depth) in metres
    pub footprint_m: (f64, f64),
    /// Height in metres.
    #[serde(default = "d_height")]
    pub height_m: f64,
    /// Mean time between failures (calendar hours)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(extend("exclusiveMinimum" = 0))]
    pub mtbf_h: Option<f64>,
    /// Mean time to repair (hours)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(extend("exclusiveMinimum" = 0))]
    pub mttr_h: Option<f64>,
    /// Distribution of time to failure.
    #[serde(default)]
    pub failure_dist: FailureDist,
    /// Shape k; k > 1 means wear-out
    #[serde(default = "d_weibull_shape")]
    #[schemars(extend("exclusiveMinimum" = 0))]
    pub weibull_shape: f64,
    /// Distribution of time to repair.
    #[serde(default)]
    pub repair_dist: RepairDist,
    /// Coefficient of variation of repair time
    #[serde(default = "d_repair_cv")]
    #[schemars(range(min = 0))]
    pub repair_cv: f64,
    /// Precursor window before a failure
    #[serde(default = "d_degradation_window")]
    #[schemars(range(min = 0))]
    pub degradation_window_h: f64,
    /// Name of a built-in sensor set, e.g. 'etch'
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sensor_template: Option<String>,
    /// Extra or overriding sensors
    #[serde(default)]
    pub sensors: Vec<SensorSpec>,
    /// Preventive maintenance plans
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pm: Vec<Maintenance>,
    /// Sequence-dependent setup times; a change not listed takes the step's setup_min
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub setup_changes: Vec<SetupChange>,
    /// Path/URI of the USD asset
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usd_asset: Option<String>,
    /// Asset Administration Shell id
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aas_id: Option<String>,
    /// Condition monitoring: alarms ahead of failures that a maintenance policy may act on
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub monitoring: Option<ConditionMonitoring>,
    /// Process drift (ADR 0009): rework its process adds per day since the tool's last renewal, less what run-to-run control cancels
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub drift: Option<ProcessDrift>,
    /// PMs done together in one stop: when one starts, the due plans and shorter ones due soon join it (without: each plan has a stop of its own)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pm_merge: Option<PmMerge>,
    /// Probability that a failure during processing scraps the lots of the job: they leave the line, and the tool is empty after the repair. Otherwise, and in a setup, the job resumes
    #[serde(default, skip_serializing_if = "is_zero_f64")]
    #[schemars(extend("minimum" = 0, "maximum" = 1, "default" = 0.0))]
    pub scrap_on_failure: f64,
    /// Failures that damage the tool: some take a much longer repair (without: every repair is drawn around mttr_h)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub major_failure: Option<MajorFailure>,
    /// Tools (by id) that fail, are repaired or maintained unlike the others of the type
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub tools: BTreeMap<String, ToolModel>,
}

/// How one tool fails, is repaired and maintained where it differs from its
/// equipment type (`EquipmentType::tools`): what is left out is as the type
/// has it. The simulator runs it so; the capacity plan, which counts tools
/// rather than naming them, takes every tool to be like its type.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct ToolModel {
    /// Mean time between failures (calendar hours)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(extend("exclusiveMinimum" = 0))]
    pub mtbf_h: Option<f64>,
    /// Distribution of time to failure
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure_dist: Option<FailureDist>,
    /// Shape k; k > 1 means wear-out
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(extend("exclusiveMinimum" = 0))]
    pub weibull_shape: Option<f64>,
    /// Mean time to repair (hours); a tool with its own has the type's major failures only if they are given here too
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(extend("exclusiveMinimum" = 0))]
    pub mttr_h: Option<f64>,
    /// Distribution of time to repair
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repair_dist: Option<RepairDist>,
    /// Coefficient of variation of repair time
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0))]
    pub repair_cv: Option<f64>,
    /// Failures that damage the tool
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub major_failure: Option<MajorFailure>,
    /// Preventive maintenance plans, in place of all the type's (an empty list: none)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pm: Option<Vec<Maintenance>>,
}

impl ToolModel {
    /// What a tool that is as `own` has unlike its type `eq`, of the fields a
    /// tool can have its own of.
    pub fn between(eq: &EquipmentType, own: &EquipmentType) -> Self {
        let repairs = own.mttr_h != eq.mttr_h || own.major_failure != eq.major_failure;
        Self {
            mtbf_h: own.mtbf_h.filter(|_| own.mtbf_h != eq.mtbf_h),
            failure_dist: (own.failure_dist != eq.failure_dist).then_some(own.failure_dist),
            weibull_shape: (own.weibull_shape != eq.weibull_shape).then_some(own.weibull_shape),
            mttr_h: own.mttr_h.filter(|_| repairs),
            repair_dist: (own.repair_dist != eq.repair_dist).then_some(own.repair_dist),
            repair_cv: (own.repair_cv != eq.repair_cv).then_some(own.repair_cv),
            major_failure: own.major_failure.clone().filter(|_| repairs),
            pm: (own.pm != eq.pm).then(|| own.pm.clone()),
        }
    }
}

/// Failures of an equipment type that damage the tool (parts broken by a worn
/// one, a contaminated chamber, a wait for spares): a failure is a major one
/// with `probability`, and its repair then takes `mttr_h` on average instead
/// of the type's `mttr_h` (same distribution and `repair_cv`). With
/// `from_age_h` only failures of a tool that has run at least so long since it
/// was as good as new can be: PMs that restore the tool in time then prevent
/// the major failures, whatever the failure distribution.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct MajorFailure {
    /// Probability that a failure is a major one
    #[schemars(extend("exclusiveMinimum" = 0, "maximum" = 1))]
    pub probability: f64,
    /// Mean time to repair after a major failure (hours)
    #[schemars(extend("exclusiveMinimum" = 0))]
    pub mttr_h: f64,
    /// Hours of the tool's virtual age (since a repair or a PM that restores it) from which failures can be major ones
    #[serde(default, skip_serializing_if = "is_zero_f64")]
    #[schemars(range(min = 0.0), extend("default" = 0.0))]
    pub from_age_h: f64,
}

impl MajorFailure {
    /// A failure is a major one with `probability`, repaired in `mttr_h` hours on average.
    pub fn new(probability: f64, mttr_h: f64) -> Self {
        Self { probability, mttr_h, from_age_h: 0.0 }
    }
}

impl Validate for MajorFailure {
    fn check(&self, path: &str, issues: &mut Vec<Issue>) {
        Checker::new(path, issues)
            .gt("probability", self.probability, 0.0)
            .le("probability", self.probability, 1.0)
            .gt("mttr_h", self.mttr_h, 0.0)
            .ge("from_age_h", self.from_age_h, 0.0);
    }
}

/// Merged PMs of an equipment type: when a PM starts, the tool's other due
/// plans, and those no longer than it within `window` of their interval of
/// falling due, are done in the same stop. The stop takes the longest of them in full and each
/// other one `saved_h` hours less than alone (stopping, cooling down and
/// requalifying once; what the longer one covers already), at least 0. A plan
/// done early counts its next interval from then. Plans by drift
/// (`at_drift`) join only once due: any PM restarts the drift. The capacity
/// plan counts the PMs as if apart.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct PmMerge {
    /// Share of a plan's own interval it may be done early to join a PM at least as long (0: only plans already due join)
    #[serde(default, skip_serializing_if = "is_zero_f64")]
    #[schemars(extend("minimum" = 0, "exclusiveMaximum" = 1, "default" = 0.0))]
    pub window: f64,
    /// Hours each PM that joins a longer one takes less than alone
    #[serde(default, skip_serializing_if = "is_zero_f64")]
    #[schemars(range(min = 0.0), extend("default" = 0.0))]
    pub saved_h: f64,
}

impl PmMerge {
    /// Plans join up to `window` of their interval early, each `saved_h` hours shorter.
    pub fn new(window: f64, saved_h: f64) -> Self {
        Self { window, saved_h }
    }
}

impl Validate for PmMerge {
    fn check(&self, path: &str, issues: &mut Vec<Issue>) {
        Checker::new(path, issues).ge("window", self.window, 0.0).lt("window", self.window, 1.0).ge(
            "saved_h",
            self.saved_h,
            0.0,
        );
    }
}

/// Process drift of an equipment type (ADR 0009): from a tool's last
/// renewal (end of a repair, PM or predictive maintenance) its process
/// adds `rework_per_day` to the rework probability of the route's rework
/// loops it runs in, less the share `apc` that run-to-run control cancels,
/// up to `max_rework` in all. With `apc_lag_days` L instead, run-to-run
/// control holds the drift at a lag: it adds `rework_per_day` x L x (1 -
/// exp(-days / L)), levelling off at `rework_per_day` x L.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct ProcessDrift {
    /// Rework probability added per day since the tool's last renewal
    #[schemars(extend("exclusiveMinimum" = 0))]
    pub rework_per_day: f64,
    /// Cap on a step's rework probability with drift (at least its own)
    #[serde(default = "d_max_rework", skip_serializing_if = "is_max_rework")]
    #[schemars(extend("exclusiveMinimum" = 0, "exclusiveMaximum" = 1, "default" = 0.5))]
    pub max_rework: f64,
    /// Share of the drift run-to-run control (APC) cancels
    #[serde(default, skip_serializing_if = "is_zero_f64")]
    #[schemars(extend("minimum" = 0, "maximum" = 1, "default" = 0.0))]
    pub apc: f64,
    /// Run-to-run control as a lag instead of a share (not with apc): the drift added levels off at rework_per_day x apc_lag_days, approached as 1 - exp(-days / apc_lag_days)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(extend("exclusiveMinimum" = 0))]
    pub apc_lag_days: Option<f64>,
    /// The sensor of the type (own or from its template) that shows this drift: it ages rework_per_day x sensor_change a day, in place of its own aging_per_day
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sensor: Option<String>,
    /// With sensor: the sensor's change per unit of rework probability the drift adds (signed, not 0)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sensor_change: Option<f64>,
}

fn d_max_rework() -> f64 {
    0.5
}

fn is_max_rework(x: &f64) -> bool {
    *x == 0.5
}

impl ProcessDrift {
    /// Drift of `rework_per_day` with the default cap and no APC.
    pub fn new(rework_per_day: f64) -> Self {
        Self {
            rework_per_day,
            max_rework: d_max_rework(),
            apc: 0.0,
            apc_lag_days: None,
            sensor: None,
            sensor_change: None,
        }
    }

    /// The rework probability it adds `days` after a renewal (before the cap).
    pub fn added(&self, days: f64) -> f64 {
        match self.apc_lag_days {
            Some(lag) => self.rework_per_day * lag * (1.0 - libm::exp(-days.max(0.0) / lag)),
            None => self.rework_per_day * days.max(0.0) * (1.0 - self.apc),
        }
    }

    /// Days after a renewal until it adds `p` (infinite when APC cancels it
    /// all, or holds it below `p`).
    pub fn days_to(&self, p: f64) -> f64 {
        if let Some(lag) = self.apc_lag_days {
            let level = self.rework_per_day * lag;
            return if p < level { -lag * libm::log(1.0 - p / level) } else { f64::INFINITY };
        }
        let rate = self.rework_per_day * (1.0 - self.apc);
        if rate > 0.0 { p / rate } else { f64::INFINITY }
    }

    /// The linked sensor's ageing per day (`rework_per_day x sensor_change`), if one is named.
    pub fn sensor_aging_per_day(&self) -> Option<f64> {
        self.sensor.as_ref().and(self.sensor_change).map(|c| self.rework_per_day * c)
    }

    /// Links the sensor `id`, which then ages `change` per unit of rework probability added.
    pub fn with_sensor(mut self, id: &str, change: f64) -> Self {
        (self.sensor, self.sensor_change) = (Some(id.into()), Some(change));
        self
    }
}

impl Validate for ProcessDrift {
    fn check(&self, path: &str, issues: &mut Vec<Issue>) {
        let mut c = Checker::new(path, issues);
        c.gt("rework_per_day", self.rework_per_day, 0.0)
            .gt("max_rework", self.max_rework, 0.0)
            .ge("apc", self.apc, 0.0)
            .le("apc", self.apc, 1.0);
        if self.max_rework >= 1.0 || self.max_rework.is_nan() {
            c.fail("max_rework", "must be below 1".into());
        }
        c.gt_opt("apc_lag_days", self.apc_lag_days, 0.0);
        if self.apc_lag_days.is_some() && self.apc != 0.0 {
            c.fail("apc_lag_days", "give apc or apc_lag_days, not both".into());
        }
        if self.sensor.is_some() != self.sensor_change.is_some() {
            c.fail("sensor_change", "sensor and sensor_change go together".into());
        }
        if let Some(x) = self.sensor_change {
            if x == 0.0 || !x.is_finite() {
                c.fail("sensor_change", "must be a finite number other than 0".into());
            }
        }
    }
}

/// Condition monitoring of an equipment type (ADR 0007): a detector that
/// raises a `condition_alarm` `lead_h` before a share `recall` of the
/// failures. A `Scenario::maintenance_policy` decides whether the tool is
/// maintained, which averts the failure.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct ConditionMonitoring {
    /// Hours before a failure the alarm comes
    #[schemars(extend("exclusiveMinimum" = 0))]
    pub lead_h: f64,
    /// Share of failures that get an alarm
    #[serde(default = "d_one_f64", skip_serializing_if = "is_one")]
    #[schemars(extend("minimum" = 0, "maximum" = 1, "default" = 1.0))]
    pub recall: f64,
    /// Hours a maintenance after an alarm takes (tool state PM); it renews the tool like a repair
    #[schemars(extend("exclusiveMinimum" = 0))]
    pub maintenance_h: f64,
    /// False alarms (no failure coming) per week and tool, on average, while the tool is up
    #[serde(default, skip_serializing_if = "is_zero_f64")]
    #[schemars(range(min = 0.0), extend("default" = 0.0))]
    pub false_alarms_per_week: f64,
}

impl Validate for ConditionMonitoring {
    fn check(&self, path: &str, issues: &mut Vec<Issue>) {
        Checker::new(path, issues)
            .gt("lead_h", self.lead_h, 0.0)
            .ge("recall", self.recall, 0.0)
            .le("recall", self.recall, 1.0)
            .gt("maintenance_h", self.maintenance_h, 0.0)
            .ge("false_alarms_per_week", self.false_alarms_per_week, 0.0);
    }
}

impl Validate for EquipmentType {
    fn check(&self, path: &str, issues: &mut Vec<Issue>) {
        Checker::new(path, issues)
            .gt_opt("mtbf_h", self.mtbf_h, 0.0)
            .gt_opt("mttr_h", self.mttr_h, 0.0)
            .gt("weibull_shape", self.weibull_shape, 0.0)
            .ge("repair_cv", self.repair_cv, 0.0)
            .ge("degradation_window_h", self.degradation_window_h, 0.0)
            .ge("scrap_on_failure", self.scrap_on_failure, 0.0)
            .le("scrap_on_failure", self.scrap_on_failure, 1.0)
            .each("sensors", &self.sensors)
            .each("pm", &self.pm)
            .each("setup_changes", &self.setup_changes);
        if let Some(d) = &self.drift {
            d.check(&format!("{path}.drift"), issues);
            if let Some(id) = d.sensor.as_deref() {
                if self.sensors.iter().any(|s| s.id == id && s.aging_per_day != 0.0) {
                    Checker::new(path, issues)
                        .fail("drift.sensor", format!("sensor {id:?} ages with the drift: leave its aging_per_day 0"));
                }
            }
        }
        for (i, m) in self.pm.iter().enumerate() {
            if let Some(name) = m.covers.iter().find(|&c| self.pm.iter().all(|p| &p.name != c)) {
                Checker::new(path, issues).fail(&format!("pm[{i}].covers"), format!("no pm plan {name:?}"));
            }
            if self.covered_pms(i).contains(&i) {
                Checker::new(path, issues)
                    .fail(&format!("pm[{i}].covers"), "a pm plan must not cover itself, nor through others".into());
            }
            if m.at_drift.is_some() && self.drift.is_none() {
                Checker::new(path, issues).fail(&format!("pm[{i}].at_drift"), "needs the type's drift".into());
            }
        }
        if let Some(m) = &self.major_failure {
            m.check(&format!("{path}.major_failure"), issues);
        }
        if let Some(m) = &self.pm_merge {
            m.check(&format!("{path}.pm_merge"), issues);
        }
        if let Some(m) = &self.monitoring {
            m.check(&format!("{path}.monitoring"), issues);
        }
        // a tool's own model has to make sense in place of the type's
        let sound = issues.len();
        for id in self.tools.keys() {
            if issues.len() == sound {
                self.of_tool(id).check(&format!("{path}.tools[{id}]"), issues);
            }
        }
        // sensors with a common cause share its fault intervals
        let mut causes: BTreeMap<&str, (f64, f64)> = BTreeMap::new();
        for (i, s) in self.sensors.iter().enumerate() {
            let Some(f) = s.fault.as_ref() else { continue };
            let Some(c) = f.common.as_deref() else { continue };
            let first = *causes.entry(c).or_insert((f.per_week, f.duration_h));
            if first != (f.per_week, f.duration_h) {
                Checker::new(path, issues).fail(
                    &format!("sensors[{i}].fault"),
                    format!("faults with common cause {c:?} need the same per_week and duration_h"),
                );
            }
        }
    }
}

/// The setup time of one change of setup state on a tool (a setup matrix entry).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct SetupChange {
    /// Setup state before; none means from any state (including a tool not set up yet)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    /// Setup state after
    pub to: String,
    /// Minutes the change takes
    #[schemars(range(min = 0))]
    pub setup_min: f64,
    /// Setup campaign: jobs the tool runs in the new state before it changes again, while lots that need no change wait in the top rank of its queue
    #[serde(default = "d_one_u32", skip_serializing_if = "is_one_u32")]
    #[schemars(range(min = 1), extend("default" = 1))]
    pub min_runs: u32,
}

impl Validate for SetupChange {
    fn check(&self, path: &str, issues: &mut Vec<Issue>) {
        Checker::new(path, issues).ge("setup_min", self.setup_min, 0.0).gt("min_runs", f64::from(self.min_runs), 0.0);
    }
}

impl EquipmentType {
    /// The type as the tool `tool` has it: with its own model
    /// (`EquipmentType::tools`) in place, and no `tools`.
    pub fn of_tool(&self, tool: &str) -> EquipmentType {
        let mut out = self.clone();
        out.tools = BTreeMap::new();
        let Some(own) = self.tools.get(tool) else { return out };
        out.mtbf_h = own.mtbf_h.or(out.mtbf_h);
        out.failure_dist = own.failure_dist.unwrap_or(out.failure_dist);
        out.weibull_shape = own.weibull_shape.unwrap_or(out.weibull_shape);
        if own.mttr_h.is_some() || own.major_failure.is_some() {
            out.major_failure = own.major_failure.clone();
        }
        out.mttr_h = own.mttr_h.or(out.mttr_h);
        out.repair_dist = own.repair_dist.unwrap_or(out.repair_dist);
        out.repair_cv = own.repair_cv.unwrap_or(out.repair_cv);
        if let Some(pm) = &own.pm {
            out.pm = pm.clone();
        }
        out
    }

    /// The type as most of its tools have it, then as each tool with a model
    /// of its own does ([`EquipmentType::of_tool`]).
    pub fn models(&self) -> impl Iterator<Item = EquipmentType> + '_ {
        // no tool has an empty id
        std::iter::once("").chain(self.tools.keys().map(String::as_str)).map(|t| self.of_tool(t))
    }

    /// The type with `f` done to it and to each tool's own model alike; a
    /// tool that is then like the type has none any more. Of a tool's model
    /// only what [`ToolModel`] holds is kept.
    #[must_use]
    pub fn map_models(&self, mut f: impl FnMut(&EquipmentType) -> EquipmentType) -> EquipmentType {
        let mut out = f(&self.of_tool(""));
        let own = |id: &String| (id.clone(), ToolModel::between(&out, &f(&self.of_tool(id))));
        let tools = self.tools.keys().map(own).filter(|(_, m)| *m != ToolModel::default()).collect();
        out.tools = tools;
        out
    }

    /// Multiplies the mean repair times, that after a major failure too, and
    /// those of tools with their own.
    pub fn scale_repairs(&mut self, factor: f64) {
        self.mttr_h = self.mttr_h.map(|h| h * factor);
        if let Some(m) = &mut self.major_failure {
            m.mttr_h *= factor;
        }
        for t in self.tools.values_mut() {
            t.mttr_h = t.mttr_h.map(|h| h * factor);
            if let Some(m) = &mut t.major_failure {
                m.mttr_h *= factor;
            }
        }
    }

    /// The PM plans (by position in `pm`, ascending) whose work plan `plan`
    /// includes: those it `covers`, and what they cover in turn.
    pub fn covered_pms(&self, plan: usize) -> Vec<usize> {
        let mut covered = vec![false; self.pm.len()];
        let mut open = vec![plan];
        while let Some(p) = open.pop() {
            for (i, m) in self.pm.iter().enumerate() {
                if !covered[i] && self.pm[p].covers.contains(&m.name) {
                    covered[i] = true;
                    open.push(i);
                }
            }
        }
        (0..covered.len()).filter(|&i| covered[i]).collect()
    }

    /// Keeps the PM plans `keep` answers true for; the others go from the
    /// lists of those that cover them too, whose own plans stay covered.
    pub fn retain_pm(&mut self, keep: impl Fn(&Maintenance) -> bool) {
        let covers: Vec<Vec<String>> = (0..self.pm.len())
            .map(|i| {
                if self.pm[i].covers.iter().all(|c| self.pm.iter().all(|m| &m.name != c || keep(m))) {
                    return self.pm[i].covers.clone();
                }
                let covered = self.covered_pms(i).into_iter().map(|c| &self.pm[c]);
                covered.filter(|m| keep(m)).map(|m| m.name.clone()).collect()
            })
            .collect();
        for (m, c) in self.pm.iter_mut().zip(covers) {
            m.covers = c;
        }
        self.pm.retain(|m| keep(m));
    }

    /// Minutes to change a tool from setup state `from` to `to`: the entry for
    /// exactly this change, else the one from any state, else `default`.
    pub fn setup_min(&self, from: Option<&str>, to: &str, default: f64) -> f64 {
        self.setup_change(from, to).map_or(default, |c| c.setup_min)
    }

    /// The matrix entry for changing from `from` to `to`: the one for exactly
    /// this change, else the one from any state.
    pub fn setup_change(&self, from: Option<&str>, to: &str) -> Option<&SetupChange> {
        let exact = self.setup_changes.iter().find(|c| c.to == to && from.is_some() && c.from.as_deref() == from);
        exact.or_else(|| self.setup_changes.iter().find(|c| c.to == to && c.from.is_none()))
    }
}

/// A preventive maintenance plan: every `every_h` calendar hours (time based),
/// every `every_wafers` wafers processed (counter based) or when the tool's
/// process drift reaches `at_drift` (drift based, ADR 0009), the tool stops
/// for `duration_h`. A PM that falls due while the tool is busy or down
/// starts when it would turn idle.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct Maintenance {
    /// PM name.
    pub name: String,
    /// Calendar hours between PMs (time based)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(extend("exclusiveMinimum" = 0))]
    pub every_h: Option<f64>,
    /// Wafers processed between PMs (counter based)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1))]
    pub every_wafers: Option<u32>,
    /// Rework probability the tool's process drift adds at which the PM is
    /// due (drift based; needs the equipment type's `drift`). Any renewal
    /// (repair, PM, predictive maintenance) restarts the drift.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(extend("exclusiveMinimum" = 0, "exclusiveMaximum" = 1))]
    pub at_drift: Option<f64>,
    /// Hours the tool is down for the PM (the mean when duration_offset_h is set)
    #[schemars(extend("exclusiveMinimum" = 0))]
    pub duration_h: f64,
    /// Random PM durations: uniform within duration_h +/- this
    #[serde(default, skip_serializing_if = "is_zero_f64")]
    #[schemars(range(min = 0.0), extend("default" = 0.0))]
    pub duration_offset_h: f64,
    /// Hours to the first time-based PM; default every_h
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0))]
    pub first_h: Option<f64>,
    /// The PM leaves the tool as good as new: the failure due is cancelled
    /// and a new time to failure is drawn at the PM's end (only Weibull
    /// failures with a shape above 1 fail less for it)
    #[serde(default, skip_serializing_if = "is_false")]
    #[schemars(extend("default" = false))]
    pub as_good_as_new: bool,
    /// Imperfect maintenance (Kijima type I): the PM takes this share off the
    /// tool's virtual age, and the next failure is drawn given the age left
    /// (1 = as good as new; not with as_good_as_new)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(extend("exclusiveMinimum" = 0, "maximum" = 1))]
    pub restoration: Option<f64>,
    /// Names of the type's plans whose work this PM includes, and what those cover in turn: they start their interval again with it, and one due at the same time is not done apart. The PM's own duration and restoration stand for all of it. The capacity plan counts the PMs as if apart
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub covers: Vec<String>,
    /// Share of its interval the PM may run over to wait for one that covers it: when it falls due and a covering plan, counted the same way (hours or wafers), falls due within that, it is left to it (0: never). If the other then does not come in time, it falls due at the limit at the latest
    #[serde(default, skip_serializing_if = "is_zero_f64")]
    #[schemars(extend("minimum" = 0, "exclusiveMaximum" = 1, "default" = 0.0))]
    pub grace: f64,
}

impl Maintenance {
    /// The share of the tool's age the PM takes off: `restoration`, 1 when
    /// as good as new, else 0.
    pub fn restored_share(&self) -> f64 {
        self.restoration.unwrap_or(if self.as_good_as_new { 1.0 } else { 0.0 })
    }
}

impl Validate for Maintenance {
    fn check(&self, path: &str, issues: &mut Vec<Issue>) {
        let mut c = Checker::new(path, issues);
        c.gt_opt("every_h", self.every_h, 0.0)
            .gt_opt("every_wafers", self.every_wafers.map(f64::from), 0.0)
            .gt_opt("at_drift", self.at_drift, 0.0)
            .gt_opt("restoration", self.restoration, 0.0)
            .gt("duration_h", self.duration_h, 0.0)
            .ge("duration_offset_h", self.duration_offset_h, 0.0)
            .ge_opt("first_h", self.first_h, 0.0)
            .ge("grace", self.grace, 0.0)
            .lt("grace", self.grace, 1.0);
        if self.duration_offset_h > 0.0 {
            c.lt("duration_offset_h", self.duration_offset_h, self.duration_h);
        }
        if self.restoration.is_some_and(|r| r > 1.0) {
            c.fail("restoration", "must be at most 1".into());
        }
        if self.as_good_as_new && self.restoration.is_some() {
            c.fail("restoration", "give restoration or as_good_as_new, not both".into());
        }
        if self.at_drift.is_some_and(|d| d >= 1.0 || d.is_nan()) {
            c.fail("at_drift", "must be below 1".into());
        }
        let triggers = usize::from(self.every_h.is_some())
            + usize::from(self.every_wafers.is_some())
            + usize::from(self.at_drift.is_some());
        if triggers != 1 {
            c.fail("every_h", "give exactly one of every_h, every_wafers and at_drift".into());
        }
        if let Some(every) = self.every_h.filter(|&e| self.duration_h + self.duration_offset_h >= e) {
            // the longest PM must end before the next one is due
            c.fail(
                "duration_h",
                format!("must be < every_h ({every}), got {}", self.duration_h + self.duration_offset_h),
            );
        }
    }
}

// ---------------------------------------------------------- capacity (M4)

/// A set of identical tools that share one queue.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct ToolGroup {
    /// Tool group id.
    pub id: String,
    /// Equipment type of every tool in the group.
    pub equipment_type: String,
    /// Number of tools.
    #[schemars(range(min = 1))]
    pub count: u32,
    /// Name of a registered dispatcher.
    #[serde(default = "d_dispatch_rule")]
    pub dispatch_rule: String,
    /// Planned utilisation from the capacity model.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub utilization_planned: Option<f64>,
}

impl Validate for ToolGroup {
    fn check(&self, path: &str, issues: &mut Vec<Issue>) {
        Checker::new(path, issues).ge("count", f64::from(self.count), 1.0);
    }
}

// ------------------------------------------------------------ layout (M5)

/// Where one tool stands.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct Placement {
    /// The tool.
    pub tool_id: String,
    /// Its tool group.
    pub tool_group: String,
    /// The bay it stands in.
    pub bay: String,
    /// Centre x (metres).
    pub x_m: f64,
    /// Centre y (metres).
    pub y_m: f64,
    /// Rotation about the vertical axis.
    #[serde(default)]
    pub rotation_deg: f64,
}

/// A rectangular bay.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct Bay {
    /// Bay id.
    pub id: String,
    /// Corner x (metres).
    pub x_m: f64,
    /// Corner y (metres).
    pub y_m: f64,
    /// Extent along x.
    pub width_m: f64,
    /// Extent along y.
    pub length_m: f64,
    /// Which way the front (the AMHS side, where the port is) faces: south = its edge at y_m, north = at y_m + length_m
    #[serde(default, skip_serializing_if = "is_south")]
    #[schemars(extend("default" = "south"))]
    pub faces: Facing,
}

impl Bay {
    /// y of the bay's front edge (where its port is).
    pub fn front_y(&self) -> f64 {
        match self.faces {
            Facing::South => self.y_m,
            Facing::North => self.y_m + self.length_m,
        }
    }
}

/// Bays and tool placements of one site.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct Layout {
    /// Layout id.
    pub id: String,
    /// The site.
    pub site_id: String,
    /// Bays.
    pub bays: Vec<Bay>,
    /// Tool placements.
    pub placements: Vec<Placement>,
    /// Constraint violations
    #[serde(default)]
    pub issues: Vec<String>,
}

impl Validate for Layout {
    fn check(&self, _path: &str, _issues: &mut Vec<Issue>) {}
}

// -------------------------------------------------------------- AMHS (M6)

/// A point of the transport network.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct AmhsNode {
    /// Node id.
    pub id: String,
    /// x (metres).
    pub x_m: f64,
    /// y (metres).
    pub y_m: f64,
    /// Role of the node.
    #[serde(default)]
    pub kind: NodeKind,
    /// The tool, for a port.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_id: Option<String>,
}

/// A directed rail segment.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct AmhsEdge {
    /// From node.
    pub src: String,
    /// To node.
    pub dst: String,
    /// Length in metres.
    pub length_m: f64,
    /// Speed limit on this segment (e.g. a curve); vehicles run at the slower of it and their own speed
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0))]
    pub max_speed_m_s: Option<f64>,
    /// One-way lanes side by side on this segment under rail blocking (None: the scenario's `RailBlocking.lanes`)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1))]
    pub lanes: Option<u32>,
}

impl AmhsEdge {
    /// A segment without a speed limit.
    pub fn new(src: impl Into<String>, dst: impl Into<String>, length_m: f64) -> Self {
        Self { src: src.into(), dst: dst.into(), length_m, max_speed_m_s: None, lanes: None }
    }

    /// Its length at `vehicle_speed_m_s`: a slower limit counts the segment
    /// longer by the speed ratio (no limit, or a faster one: the length itself).
    pub fn travel_m(&self, vehicle_speed_m_s: f64) -> f64 {
        match self.max_speed_m_s {
            Some(v) if v < vehicle_speed_m_s => self.length_m * (vehicle_speed_m_s / v),
            _ => self.length_m,
        }
    }
}

/// The transport network and its vehicles.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct AmhsGraph {
    /// Graph id.
    pub id: String,
    /// Nodes.
    pub nodes: Vec<AmhsNode>,
    /// Directed edges.
    pub edges: Vec<AmhsEdge>,
    /// Vehicle speed.
    #[serde(default = "d_vehicle_speed")]
    pub vehicle_speed_m_s: f64,
    /// Number of vehicles.
    #[serde(default = "d_vehicles")]
    pub vehicles: u32,
    /// Vehicle acceleration in m/s²: every trip starts from standstill and
    /// ends in one (`None`: vehicles drive at full speed throughout).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vehicle_accel_m_s2: Option<f64>,
    /// Vehicle deceleration in m/s² (`None`: the acceleration).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vehicle_decel_m_s2: Option<f64>,
}

impl AmhsGraph {
    /// Minutes a trip of `travel_m` ([`AmhsEdge::travel_m`] summed) takes
    /// over `travel_m` at full speed, for speeding up from standstill and
    /// slowing down to one: a trapezoidal speed profile, a triangular one
    /// when the trip is too short to reach full speed. 0 without
    /// `vehicle_accel_m_s2`. Speed limits count as longer rail, so the ramps
    /// are those of full speed.
    pub fn ramp_min(&self, travel_m: f64) -> f64 {
        let Some(a) = self.vehicle_accel_m_s2 else { return 0.0 };
        if travel_m <= 0.0 {
            return 0.0;
        }
        let b = self.vehicle_decel_m_s2.unwrap_or(a);
        let v = self.vehicle_speed_m_s;
        let ramps_m = v * v / (2.0 * a) + v * v / (2.0 * b);
        let extra_s = if travel_m >= ramps_m {
            v / (2.0 * a) + v / (2.0 * b)
        } else {
            let peak = (2.0 * travel_m * a * b / (a + b)).sqrt();
            peak / a + peak / b - travel_m / v
        };
        extra_s / 60.0
    }
}

impl Validate for AmhsGraph {
    fn check(&self, path: &str, issues: &mut Vec<Issue>) {
        let mut c = Checker::new(path, issues);
        if self.edges.iter().any(|e| e.max_speed_m_s.is_some_and(|v| v <= 0.0 || v.is_nan())) {
            c.fail("edges", "max_speed_m_s must be positive".into());
        }
        if self.edges.iter().any(|e| e.lanes == Some(0)) {
            c.fail("edges", "lanes must be at least 1".into());
        }
        for (name, x) in
            [("vehicle_accel_m_s2", self.vehicle_accel_m_s2), ("vehicle_decel_m_s2", self.vehicle_decel_m_s2)]
        {
            if x.is_some_and(|x| x <= 0.0 || x.is_nan()) {
                c.fail(name, "must be positive".into());
            }
        }
        if self.vehicle_decel_m_s2.is_some() && self.vehicle_accel_m_s2.is_none() {
            c.fail("vehicle_decel_m_s2", "needs vehicle_accel_m_s2".into());
        }
    }
}

// ---------------------------------------------------------- scenario (M7)

/// Settings of one simulation run.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct Scenario {
    /// Scenario id.
    pub id: String,
    /// Simulated hours.
    #[serde(default = "d_horizon")]
    #[schemars(extend("exclusiveMinimum" = 0))]
    pub horizon_h: f64,
    /// Random seed.
    #[serde(default)]
    pub seed: u64,
    /// Fixed transport time; None = derive from AMHS graph
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transport_min: Option<f64>,
    /// Random transport times: with transport_min, each move takes a uniform time within transport_min +/- this
    #[serde(default, skip_serializing_if = "is_zero_f64")]
    #[schemars(range(min = 0.0), extend("default" = 0.0))]
    pub transport_offset_min: f64,
    /// Longest a batch tool waits for a full batch
    #[serde(default = "d_max_batch_wait")]
    #[schemars(range(min = 0))]
    pub max_batch_wait_min: f64,
    /// Simulate breakdowns from MTBF/MTTR
    #[serde(default = "d_true")]
    pub failures: bool,
    /// Default sensor sampling period
    #[serde(default = "d_sensor_period")]
    #[schemars(extend("exclusiveMinimum" = 0))]
    pub sensor_period_min: f64,
    /// Maintenance policy plugin that answers condition alarms (e.g. 'predictive'); none = alarms are only recorded
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub maintenance_policy: Option<String>,
    /// Moves need one of the AMHS graph's vehicles: lots wait for a free one, which drives empty to fetch them
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[schemars(extend("default" = false))]
    pub vehicle_contention: bool,
    /// Vehicles block each other on the rail (needs vehicle_contention): they drive edge by edge, an edge holds as many as fit at the spacing
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rail_blocking: Option<RailBlocking>,
    /// Bays hold a limited number of lots: a lot whose bay is full waits in the stocker nearest to it (needs a stocker in the AMHS graph)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bay_buffer: Option<BayBuffer>,
    /// When a batch tool starts a batch that is not full: 'max_wait' (when the oldest lot has waited max_batch_wait_min) or 'look_ahead' (also at once unless waiting for the lots due before then takes fewer tool minutes per lot)
    #[serde(default, skip_serializing_if = "is_max_wait")]
    #[schemars(extend("default" = "max_wait"))]
    pub batch_policy: BatchPolicy,
    /// Look-ahead batching counts the lots due within this many steps of their route (1: lots on their way to the batching step or in process just before it); a lot further back is due at its arrival plus each step's queue, process and move minutes in between
    #[serde(default = "d_one_u32", skip_serializing_if = "is_one_u32")]
    #[schemars(range(min = 1), extend("default" = 1))]
    pub look_ahead_steps: u32,
    /// Look-ahead batching also weighs the lots' waiting: tool minutes per lot-minute waited, added to the tool minutes per lot of waiting for the due lots (the waiting lots and the earlier arrivals wait until the last one comes); 0 weighs tool time only
    #[serde(default, skip_serializing_if = "is_zero_f64")]
    #[schemars(range(min = 0), extend("default" = 0.0))]
    pub batch_wait_weight: f64,
    /// Release control: planned releases wait while the line holds wip_lots lots (CONWIP) or while the work waiting for the bottleneck exceeds bottleneck_h hours a tool
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub release_control: Option<ReleaseControl>,
    /// Super hot lots hold a tool at their next step from their track-in at the current one (SMT2020's reservation), not only from the move there
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[schemars(extend("default" = false))]
    pub reserve_ahead: bool,
    /// PM phases are spread over each group's tools: of n tools the k-th (from 0) starts k/n of the way into each counter- or time-based PM interval, as in a line that has run for a while, instead of all at its start, where a group's PMs fall due together
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[schemars(extend("default" = false))]
    pub pm_stagger: bool,
    /// PMs by hours or wafers start only every pm_window_h hours, in all groups at the same time (a shutdown; a tool at work finishes its job first): each at the stop nearest to when it falls due, by hours or by the wafers of the last interval, with what its tool has due at the same stop; Maintenance.grace then has no effect, and PMs due on drift come when they are due
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(extend("exclusiveMinimum" = 0))]
    pub pm_window_h: Option<f64>,
    /// Lots run on a tool outside their group's bay ride a vehicle from the group's bay to the tool's bay after track-in (or take the fixed move time); the tool processes them when the last has arrived
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[schemars(extend("default" = false))]
    pub deliver_to_tool_bay: bool,
    /// A lot bound for a group standing in several bays goes to the bay of a free tool there when none is free in the group's bay; a free tool takes lots in its own bay first (needs deliver_to_tool_bay; not with bay_buffer)
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[schemars(extend("default" = false))]
    pub send_to_free_tool: bool,
    /// At its move's start a lot for a group standing in several bays is bound to the tool expected to be ready for it first (travel to the tool's bay against the end of its job and the work already bound to it) and goes to that tool's bay; only that tool runs it, unless the tool fails or goes into a PM first (needs deliver_to_tool_bay; not with send_to_free_tool or bay_buffer)
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[schemars(extend("default" = false))]
    pub pre_dispatch: bool,
    /// Vehicles of each bay's own on its intrabay rail: a lot rides one from the bay's port to its tool's load port at track-in and back at track-out, waiting for a free one (0: the lots ride without vehicles; needs intrabay rails; not with deliver_to_tool_bay)
    #[serde(default, skip_serializing_if = "is_zero_u32")]
    #[schemars(extend("default" = 0))]
    pub intrabay_vehicles: u32,
    /// Intrabay vehicles block each other on the intrabay rails (needs intrabay_vehicles): they drive edge by edge, an edge holds as many as fit at the spacing; with ports_on_line one loading or unloading at a load port stops the ones behind it
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub intrabay_blocking: Option<RailBlocking>,
}

/// Release control: the products' planned releases are orders; an order
/// waits (first planned, first released) while the line is full and goes in
/// when it is not. Full: `wip_lots` lots between release and ship (CONWIP),
/// or the bottleneck's work not yet started (the expected minutes of its
/// steps still ahead of the lots in the line, per tool) at `bottleneck_h`
/// hours or more (workload regulation). The release event's `value` is the
/// minutes it waited.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct ReleaseControl {
    /// Most lots in the line at once (CONWIP)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1))]
    pub wip_lots: Option<u32>,
    /// Most hours of work per bottleneck tool in the line not yet started at the bottleneck (workload regulation)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(extend("exclusiveMinimum" = 0))]
    pub bottleneck_h: Option<f64>,
    /// The bottleneck's tool group; none = the group of the highest planned utilization (else of the most work per tool)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bottleneck: Option<String>,
}

impl Validate for ReleaseControl {
    fn check(&self, path: &str, issues: &mut Vec<Issue>) {
        let mut c = Checker::new(path, issues);
        c.ge_opt("wip_lots", self.wip_lots.map(f64::from), 1.0).gt_opt("bottleneck_h", self.bottleneck_h, 0.0);
        if self.wip_lots.is_none() && self.bottleneck_h.is_none() {
            c.fail("wip_lots", "set wip_lots or bottleneck_h".into());
        }
        if self.bottleneck.is_some() && self.bottleneck_h.is_none() {
            c.fail("bottleneck", "needs bottleneck_h".into());
        }
    }
}

/// Lot room of the bays: `lots` + `lots_per_tool` x the bay's tools (at
/// least one). Lots waiting at a bay (queued or held by start control) and on
/// their way there count; lots in process do not. A lot that would exceed it
/// goes to the stocker nearest to its bay and is fetched, by rank and then the
/// time it was stored, when a place frees. Super hot lots always go to the bay.
/// A stocker holds `stocker_lots` lots (0: no limit; with all full the lot goes
/// to its bay anyway); its `cranes` store and retrieve one lot at a time
/// each, `handling_min` a lot. A lot goes to the stocker with room where the
/// cranes' backlog plus the rail minutes to the bay is least. With
/// `hold_at_origin` a lot for a full bay stays where it is (on the port of
/// the tool it left, or at the line's stocker) instead, and no stocker is
/// needed. Then `port_lots` caps the lots on a tool's port: a tool whose
/// port is full takes no job (state BLOCKED) until one leaves.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct BayBuffer {
    /// Lots a bay holds whatever its tools (side-track storage)
    #[serde(default, skip_serializing_if = "is_zero_u32")]
    #[schemars(extend("default" = 0))]
    pub lots: u32,
    /// Lots a bay holds per tool in it (load ports)
    #[serde(default, skip_serializing_if = "is_zero_u32")]
    #[schemars(extend("default" = 0))]
    pub lots_per_tool: u32,
    /// Lots a stocker holds (0: no limit); lots on their way there count
    #[serde(default, skip_serializing_if = "is_zero_u32")]
    #[schemars(extend("default" = 0))]
    pub stocker_lots: u32,
    /// Minutes the stocker's crane takes to store or retrieve a lot, one lot at a time
    #[serde(default, skip_serializing_if = "is_zero_f64")]
    #[schemars(range(min = 0), extend("default" = 0.0))]
    pub handling_min: f64,
    /// Cranes per stocker, each handling one lot at a time
    #[serde(default = "d_one_u32", skip_serializing_if = "is_one_u32")]
    #[schemars(range(min = 1), extend("default" = 1))]
    pub cranes: u32,
    /// A lot for a full bay waits where it is (the port of the tool it left) instead of in a stocker
    #[serde(default, skip_serializing_if = "is_false")]
    #[schemars(extend("default" = false))]
    pub hold_at_origin: bool,
    /// With `hold_at_origin`: lots a tool's port holds (0: no limit); a tool whose port is full takes no job (state BLOCKED)
    #[serde(default, skip_serializing_if = "is_zero_u32")]
    #[schemars(extend("default" = 0))]
    pub port_lots: u32,
}

fn is_zero_u32(v: &u32) -> bool {
    *v == 0
}

impl BayBuffer {
    /// Lots a bay with `tools` tools holds.
    pub fn capacity(&self, tools: u32) -> u32 {
        (self.lots + self.lots_per_tool * tools).max(1)
    }
}

impl Validate for BayBuffer {
    fn check(&self, path: &str, issues: &mut Vec<Issue>) {
        let mut c = Checker::new(path, issues);
        c.ge("handling_min", self.handling_min, 0.0).ge("cranes", f64::from(self.cranes), 1.0);
        if self.port_lots > 0 && !self.hold_at_origin {
            c.fail("port_lots", "needs hold_at_origin".into());
        }
    }
}

impl Default for BayBuffer {
    fn default() -> Self {
        Self {
            lots: 0,
            lots_per_tool: 0,
            stocker_lots: 0,
            handling_min: 0.0,
            cranes: 1,
            hold_at_origin: false,
            port_lots: 0,
        }
    }
}

fn d_spacing() -> f64 {
    2.0
}

fn is_spacing(v: &f64) -> bool {
    *v == d_spacing()
}

/// Rail blocking: a rail edge of length `L` holds at most `max(1, floor(L /
/// spacing_m))` vehicles at a time on each of its `lanes`; a vehicle that cannot enter the next edge
/// waits at the end of its own, blocking the ones behind it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct RailBlocking {
    /// Metres of rail a vehicle takes: its length plus the gap it keeps
    #[serde(default = "d_spacing", skip_serializing_if = "is_spacing")]
    #[schemars(extend("exclusiveMinimum" = 0, "default" = 2.0))]
    pub spacing_m: f64,
    /// Ports stand on the main line: a vehicle loading or unloading stops on
    /// the rail, and the vehicles behind it wait until it is done (each move's
    /// handling minute splits into half at the pickup and half at the drop).
    #[serde(default, skip_serializing_if = "is_false")]
    #[schemars(extend("default" = false))]
    pub ports_on_line: bool,
    /// An edge and its reverse are one track: a vehicle enters a run of
    /// two-way edges only when no oncoming vehicle holds any of them, and
    /// holds each for its direction until it leaves it.
    #[serde(default, skip_serializing_if = "is_false")]
    #[schemars(extend("default" = false))]
    pub single_track: bool,
    /// Lanes side by side on every edge, all one way: an edge holds this
    /// many times the vehicles, and a vehicle loading on the line stops the
    /// ones behind it only while every lane of its edge is held (the others
    /// overtake it).
    #[serde(default = "d_one_u32", skip_serializing_if = "is_one_u32")]
    #[schemars(range(min = 1), extend("default" = 1))]
    pub lanes: u32,
}

impl Default for RailBlocking {
    fn default() -> Self {
        Self { spacing_m: d_spacing(), ports_on_line: false, single_track: false, lanes: 1 }
    }
}

impl Validate for RailBlocking {
    fn check(&self, path: &str, issues: &mut Vec<Issue>) {
        Checker::new(path, issues).gt("spacing_m", self.spacing_m, 0.0).ge("lanes", f64::from(self.lanes), 1.0);
    }
}

impl Scenario {
    /// A scenario with every setting at its default.
    pub fn new(id: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            horizon_h: d_horizon(),
            seed: 0,
            transport_min: None,
            transport_offset_min: 0.0,
            max_batch_wait_min: d_max_batch_wait(),
            failures: true,
            sensor_period_min: d_sensor_period(),
            maintenance_policy: None,
            vehicle_contention: false,
            rail_blocking: None,
            bay_buffer: None,
            batch_policy: BatchPolicy::MaxWait,
            look_ahead_steps: 1,
            batch_wait_weight: 0.0,
            release_control: None,
            reserve_ahead: false,
            pm_stagger: false,
            pm_window_h: None,
            deliver_to_tool_bay: false,
            send_to_free_tool: false,
            pre_dispatch: false,
            intrabay_vehicles: 0,
            intrabay_blocking: None,
        }
    }
}

impl Validate for Scenario {
    fn check(&self, path: &str, issues: &mut Vec<Issue>) {
        Checker::new(path, issues)
            .gt("horizon_h", self.horizon_h, 0.0)
            .ge("max_batch_wait_min", self.max_batch_wait_min, 0.0)
            .gt("sensor_period_min", self.sensor_period_min, 0.0)
            .ge("transport_offset_min", self.transport_offset_min, 0.0)
            .gt_opt("pm_window_h", self.pm_window_h, 0.0);
        if self.transport_offset_min > 0.0 {
            match self.transport_min {
                // times stay positive
                Some(t) => {
                    Checker::new(path, issues).lt("transport_offset_min", self.transport_offset_min, t);
                }
                None => {
                    Checker::new(path, issues)
                        .fail("transport_offset_min", "transport_offset_min needs transport_min".into());
                }
            }
        }
        if let Some(b) = &self.rail_blocking {
            b.check(&format!("{path}.rail_blocking"), issues);
        }
        if let Some(b) = &self.bay_buffer {
            b.check(&format!("{path}.bay_buffer"), issues);
        }
        if let Some(b) = &self.intrabay_blocking {
            b.check(&format!("{path}.intrabay_blocking"), issues);
            if self.intrabay_vehicles == 0 {
                Checker::new(path, issues)
                    .fail("intrabay_blocking", "intrabay_blocking needs intrabay_vehicles".into());
            }
        }
        if let Some(r) = &self.release_control {
            r.check(&format!("{path}.release_control"), issues);
        }
        if self.batch_wait_weight > 0.0 && self.batch_policy != BatchPolicy::LookAhead {
            Checker::new(path, issues)
                .fail("batch_wait_weight", "batch_wait_weight needs batch_policy look_ahead".into());
        }
        Checker::new(path, issues).ge("batch_wait_weight", self.batch_wait_weight, 0.0);
        if self.look_ahead_steps == 0 {
            Checker::new(path, issues).fail("look_ahead_steps", "must be at least 1".into());
        }
        if self.look_ahead_steps > 1 && self.batch_policy != BatchPolicy::LookAhead {
            Checker::new(path, issues)
                .fail("look_ahead_steps", "look_ahead_steps needs batch_policy look_ahead".into());
        }
        if self.send_to_free_tool && !self.deliver_to_tool_bay {
            Checker::new(path, issues).fail("send_to_free_tool", "send_to_free_tool needs deliver_to_tool_bay".into());
        }
        if self.send_to_free_tool && self.bay_buffer.is_some() {
            Checker::new(path, issues)
                .fail("send_to_free_tool", "send_to_free_tool does not work with bay_buffer".into());
        }
        if self.intrabay_vehicles > 0 && self.deliver_to_tool_bay {
            Checker::new(path, issues)
                .fail("intrabay_vehicles", "intrabay_vehicles does not work with deliver_to_tool_bay".into());
        }
        if self.pre_dispatch && !self.deliver_to_tool_bay {
            Checker::new(path, issues).fail("pre_dispatch", "pre_dispatch needs deliver_to_tool_bay".into());
        }
        if self.pre_dispatch && (self.send_to_free_tool || self.bay_buffer.is_some()) {
            Checker::new(path, issues)
                .fail("pre_dispatch", "pre_dispatch does not work with send_to_free_tool or bay_buffer".into());
        }
    }
}

// ------------------------------------------------------------- events

/// A shared text of an event (an id, a state): events of a run share one
/// allocation per distinct value.
pub type Name = std::sync::Arc<str>;

/// Hands out one [`Name`] per distinct text, for readers of many events.
#[derive(Debug, Default)]
pub struct Interner(std::collections::HashSet<Name>);

impl Interner {
    /// The shared name for `text`.
    pub fn name(&mut self, text: &str) -> Name {
        if let Some(n) = self.0.get(text) {
            return n.clone();
        }
        let n: Name = text.into();
        self.0.insert(n.clone());
        n
    }

    /// Replaces the event's texts by shared ones.
    pub fn intern(&mut self, e: &mut SimEvent) {
        for field in [
            &mut e.lot_id,
            &mut e.tool_id,
            &mut e.step_id,
            &mut e.location,
            &mut e.state,
            &mut e.sensor_id,
            &mut e.vehicle_id,
        ] {
            if let Some(text) = field.as_deref() {
                *field = Some(self.name(text));
            }
        }
    }
}

/// One event, from simulation or from the real fab (same schema).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct SimEvent {
    /// Minutes since scenario start (or epoch for live)
    pub t: f64,
    /// What happened.
    pub kind: EventKind,
    /// The lot, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lot_id: Option<Name>,
    /// The tool, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_id: Option<Name>,
    /// The route step, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub step_id: Option<Name>,
    /// Where it happened (bay, port, stocker).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub location: Option<Name>,
    /// New tool state, for 'tool_state' events.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<Name>,
    /// For 'alarm' events
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sensor_id: Option<Name>,
    /// For 'alarm' events the reading; for 'queue_time_violation' events the minutes over the limit; for 'condition_alarm' and 'predictive_maintenance' events the minutes to the failure (none for a false alarm); for 'move_start' events with vehicle contention the minutes the vehicle drove empty to the lot
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<f64>,
    /// Vehicle of 'move_start' and 'move_end' events, with vehicle contention
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vehicle_id: Option<Name>,
    /// Simulated or live.
    #[serde(default)]
    pub source: Source,
}

impl SimEvent {
    /// An event with only time and kind set.
    pub fn new(t: f64, kind: EventKind) -> Self {
        Self {
            t,
            kind,
            lot_id: None,
            tool_id: None,
            step_id: None,
            location: None,
            state: None,
            sensor_id: None,
            value: None,
            vehicle_id: None,
            source: Source::Sim,
        }
    }
}

impl Validate for SimEvent {
    fn check(&self, _path: &str, _issues: &mut Vec<Issue>) {}
}

/// One sample of one sensor on one tool (sim or live).
///
/// `minutes_to_failure` is a training label for predictive maintenance:
/// the time until this tool's next failure, or None if none follows.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct SensorReading {
    /// Minutes since scenario start.
    pub t: f64,
    /// The tool.
    pub tool_id: String,
    /// The sensor.
    pub sensor_id: String,
    /// Measured value.
    pub value: f64,
    /// Tool state at the sample.
    pub state: String,
    /// Recipe running, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recipe_id: Option<String>,
    /// Recipe phase, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase: Option<String>,
    /// Nominal setpoint or level, before tool effects
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<f64>,
    /// Minutes until this tool's next failure.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub minutes_to_failure: Option<f64>,
    /// Kind of the sensor fault under way (`stuck`, `offset`), if any
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sensor_fault: Option<SensorFaultKind>,
    /// Simulated or live.
    #[serde(default)]
    pub source: Source,
}

impl Validate for SensorReading {
    fn check(&self, _path: &str, _issues: &mut Vec<Issue>) {}
}

/// Objects without constraints of their own.
macro_rules! no_constraints {
    ($($t:ty),+) => { $(impl Validate for $t { fn check(&self, _: &str, _: &mut Vec<Issue>) {} })+ };
}

no_constraints!(Placement, Bay, AmhsNode, AmhsEdge);

/// `default()` of a canonical type with fields required by the schema: those
/// empty or zero, the others at their serde defaults (what a JSON object with
/// only the required fields gives).
macro_rules! json_default {
    ($($name:ident { $($field:literal: $zero:tt),* })+) => {$(
        impl Default for $name {
            fn default() -> Self {
                serde_json::from_value(serde_json::json!({ $($field: $zero),* })).expect("the defaults deserialize")
            }
        }
    )+};
}

json_default! {
    ProductSpec { "id": "", "name": "", "route_id": "", "wafer_starts_per_month": 0.0 }
    SiteSpec { "id": "", "cleanroom_width_m": 0.0, "cleanroom_length_m": 0.0 }
    Step { "id": "", "name": "", "tool_group": "", "process_time_min": 0.0 }
    SensorSpec { "id": "", "name": "", "unit": "", "level": {} }
    EquipmentType { "id": "", "name": "", "footprint_m": [0.0, 0.0] }
    ConditionMonitoring { "lead_h": 0.0, "maintenance_h": 0.0 }
    SetupChange { "to": "", "setup_min": 0.0 }
    ToolGroup { "id": "", "equipment_type": "", "count": 0 }
    AmhsGraph { "id": "", "nodes": [], "edges": [] }
    Scenario { "id": "" }
}

/// `with` for the canonical types: they are `#[non_exhaustive]`, so other
/// crates build them from `default()` (or `new`) and set fields in a closure.
macro_rules! with {
    ($($name:ident),+) => {$(
        impl $name {
            /// Returns the value after `f` changed it:
            #[doc = concat!("`", stringify!($name), "::default().with(|x| x.field = value)`.")]
            #[must_use]
            pub fn with(mut self, f: impl FnOnce(&mut Self)) -> Self {
                f(&mut self);
                self
            }
        }
    )+};
}

with!(
    ProductSpec,
    SiteSpec,
    Step,
    QueueTimeLimit,
    RecipePhase,
    Recipe,
    Route,
    SensorSpec,
    SensorFault,
    ToolSetting,
    EquipmentType,
    ToolModel,
    ConditionMonitoring,
    SetupChange,
    Maintenance,
    ToolGroup,
    Placement,
    Bay,
    Layout,
    AmhsNode,
    AmhsEdge,
    AmhsGraph,
    Scenario,
    ReleaseControl,
    BayBuffer,
    RailBlocking,
    SimEvent,
    SensorReading
);
