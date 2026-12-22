//! Plugin traits and registry.
//!
//! Plugins are registered at compile time (ADR 0004). Each crate that provides
//! plugins exposes a `register(&mut Registry)` function; the application builds
//! one [`Registry`] and passes it on:
//!
//! ```
//! use wafertwin_core::plugins::{Dispatcher, QueueEntry, Registry};
//!
//! struct Fifo;
//! impl Dispatcher for Fifo {
//!     fn pick(&self, _queue: &[QueueEntry], _now: f64) -> usize { 0 }
//! }
//!
//! let mut registry = Registry::new();
//! registry.dispatchers.register("fifo", |_| Ok(Box::new(Fifo)));
//! let d = registry.dispatchers.get("fifo").unwrap();
//! assert_eq!(d.pick(&[QueueEntry::new("L1", 0.0)], 1.0), 0);
//! ```
//!
//! Factories take a JSON config (`Null` when none is given), so plugins such as
//! a replay source can be built from settings.

use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};

use crate::error::CoreError;
use crate::models::{AmhsGraph, EquipmentType, Layout, SimEvent, SiteSpec, ToolGroup};

/// Settings passed to a plugin factory.
pub type PluginConfig = serde_json::Value;

static NO_EQUIPMENT: BTreeMap<String, EquipmentType> = BTreeMap::new();

/// Turns a source document into raw canonical data (the `fabspec-json` shape).
pub trait IngestPlugin: Send + Sync {
    /// Whether this plugin understands `path`.
    fn can_read(&self, path: &Path) -> bool;
    /// Reads `path` into a JSON object with `products`, `site`, `routes`, ...
    fn read(&self, path: &Path) -> Result<serde_json::Value, CoreError>;
}

/// What a layout solver may use besides tool groups and site.
#[derive(Debug, Clone, Copy)]
#[non_exhaustive]
pub struct SolveContext<'a> {
    /// Equipment types by id.
    pub equipment: &'a BTreeMap<String, EquipmentType>,
    /// Lot moves per month between tool groups (from, to, lots), e.g. from
    /// `wafertwin_capacity::group_flows`; empty when not known.
    pub flows: &'a [(String, String, f64)],
}

impl<'a> SolveContext<'a> {
    /// Returns the value after `f` changed it (the type is `#[non_exhaustive]`).
    #[must_use]
    pub fn with(mut self, f: impl FnOnce(&mut Self)) -> Self {
        f(&mut self);
        self
    }
}

impl Default for SolveContext<'_> {
    fn default() -> Self {
        Self { equipment: &NO_EQUIPMENT, flows: &[] }
    }
}

/// Places tool groups into bays.
pub trait LayoutSolver: Send + Sync {
    /// Builds a layout; constraint violations go into `Layout::issues`.
    fn solve(&self, tool_groups: &[ToolGroup], site: &SiteSpec, ctx: &SolveContext<'_>) -> Layout;
}

/// A lot waiting in a tool group's queue. All times are minutes since scenario start.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct QueueEntry {
    /// The lot.
    pub lot_id: String,
    /// When it joined the queue.
    pub arrival_t: f64,
    /// When it was released.
    pub release_t: f64,
    /// When it is due: release + the product's `due_flow_factor` x raw process time.
    pub due_t: f64,
    /// Process time of the step it waits for (per batch).
    pub step_process_min: f64,
    /// Process time of this and all later steps of its route.
    pub remaining_process_min: f64,
    /// The product's priority. The simulator passes a dispatcher only the lots
    /// of the highest priority in the queue (super hot lots before all).
    pub priority: u32,
    /// Setup minutes this lot would need on the tool being loaded (0 in tool
    /// groups without setups).
    pub setup_min: f64,
    /// When the critical queue time ending at the step it waits for runs out
    /// (infinity when there is none).
    pub queue_deadline_t: f64,
    /// Work waiting at the tool group of the lot's next step, in minutes per
    /// tool there: what its running jobs have left plus the process minutes
    /// (per lot) of the lots queued there or on their way. 0 for a lot at its
    /// last step. Filled in only for dispatchers whose
    /// [`Dispatcher::needs_next_work`] is true (else 0).
    pub next_work_min: f64,
    /// Setup state the step it waits for needs (`Step::setup`; `None`: any).
    pub setup: Option<String>,
}

impl QueueEntry {
    /// An entry released at `arrival_t`, due never, with no process time: for
    /// tests of rules that look only at the queue order. Set the fields as needed.
    pub fn new(lot_id: impl Into<String>, arrival_t: f64) -> Self {
        Self {
            lot_id: lot_id.into(),
            arrival_t,
            release_t: arrival_t,
            due_t: f64::INFINITY,
            step_process_min: 0.0,
            remaining_process_min: 0.0,
            priority: 0,
            setup_min: 0.0,
            queue_deadline_t: f64::INFINITY,
            next_work_min: 0.0,
            setup: None,
        }
    }
}

/// Picks the next lot from a queue.
///
/// Called once per dispatch decision from the simulator's hot loop: keep it cheap.
pub trait Dispatcher: Send + Sync {
    /// Index into `queue` (never empty) of the lot to run next.
    fn pick(&self, queue: &[QueueEntry], now: f64) -> usize;

    /// Whether the rule reads [`QueueEntry::next_work_min`], which costs the
    /// simulator a look at the next steps' tool groups on every decision.
    fn needs_next_work(&self) -> bool {
        false
    }

    /// Whether the rule has failed (a plugin in another language raised an
    /// error; its `pick` then returns 0). The simulator stops the run with
    /// an error after the decision.
    fn failed(&self) -> bool {
        false
    }
}

/// What a maintenance policy sees of a condition alarm (ADR 0007).
#[derive(Debug, Clone, Copy)]
#[non_exhaustive]
pub struct AlarmContext<'a> {
    /// Tool that raised the alarm.
    pub tool_id: &'a str,
    /// Its tool group.
    pub tool_group: &'a str,
    /// Its state: `IDLE`, `PROD`, `SETUP` or `PM`.
    pub state: &'a str,
    /// Lots waiting in the group's queue.
    pub queue_lots: usize,
    /// Simulation time in minutes.
    pub now: f64,
    /// Tools in the group (0 when not set).
    pub tools: usize,
    /// Tools of the group neither down nor in a PM or maintenance.
    pub tools_up: usize,
    /// Minutes to the tool's next time-based PM, 0 when one is due; `None`
    /// without a time-based PM plan.
    pub pm_in_min: Option<f64>,
    /// Hours the detector warns ahead of a failure (`ConditionMonitoring::lead_h`).
    pub lead_h: f64,
    /// Minutes since the alarm: 0 at the alarm, more when the policy asked
    /// to be asked again ([`MaintenanceAction::Defer`]).
    pub alarm_age_min: f64,
}

impl<'a> AlarmContext<'a> {
    /// An alarm of `tool_id` (in `tool_group`, in `state`) at `now` with `queue_lots` waiting.
    pub fn new(tool_id: &'a str, tool_group: &'a str, state: &'a str, queue_lots: usize, now: f64) -> Self {
        let (tools, tools_up, pm_in_min, lead_h, alarm_age_min) = (0, 0, None, 0.0, 0.0);
        Self { tool_id, tool_group, state, queue_lots, now, tools, tools_up, pm_in_min, lead_h, alarm_age_min }
    }

    /// Returns the value after `f` changed it (the type is `#[non_exhaustive]`).
    #[must_use]
    pub fn with(mut self, f: impl FnOnce(&mut Self)) -> Self {
        f(&mut self);
        self
    }
}

/// A maintenance policy's answer to a condition alarm.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub enum MaintenanceAction {
    /// Carry on; the failure comes.
    Ignore,
    /// Maintain once the current job (or PM) ends, at once on an idle tool.
    AfterJob,
    /// Maintain at once; a running job pauses and resumes after it.
    Now,
    /// Maintain in the tool's next PM (it takes the longer of the two),
    /// unless the failure comes first; a PM already due starts after the
    /// current job. Like `AfterJob` without a time-based PM plan.
    WithPm,
    /// Ask again after this many minutes, unless the tool fails or is
    /// maintained meanwhile.
    Defer(f64),
}

/// Decides what a condition alarm leads to.
pub trait MaintenancePolicy: Send + Sync {
    /// The action for one alarm.
    fn on_alarm(&self, alarm: &AlarmContext<'_>) -> MaintenanceAction;

    /// Whether the policy has failed (a plugin in another language raised an
    /// error; its `on_alarm` then returns `Ignore`). The simulator stops the
    /// run with an error.
    fn failed(&self) -> bool {
        false
    }
}

/// What a viewer exporter may use besides layout and events.
#[derive(Debug, Clone, Copy)]
#[non_exhaustive]
pub struct ExportContext<'a> {
    /// Equipment types by id.
    pub equipment: &'a BTreeMap<String, EquipmentType>,
    /// The transport network, if there is one.
    pub amhs: Option<&'a AmhsGraph>,
}

impl<'a> ExportContext<'a> {
    /// Returns the value after `f` changed it (the type is `#[non_exhaustive]`).
    #[must_use]
    pub fn with(mut self, f: impl FnOnce(&mut Self)) -> Self {
        f(&mut self);
        self
    }
}

impl Default for ExportContext<'_> {
    fn default() -> Self {
        Self { equipment: &NO_EQUIPMENT, amhs: None }
    }
}

/// Writes a scene for a viewer.
pub trait ViewerBackend: Send + Sync {
    /// Writes into `out_dir` and returns the main file.
    fn export(
        &self,
        layout: &Layout,
        events: &[SimEvent],
        out_dir: &Path,
        ctx: &ExportContext<'_>,
    ) -> Result<PathBuf, CoreError>;
}

/// Events from a source as they come.
pub type EventStream<'a> = Box<dyn Iterator<Item = Result<SimEvent, CoreError>> + 'a>;

/// Streams events from a real fab (MES, SECS/GEM, OPC UA).
pub trait LiveSource: Send + Sync {
    /// Starts streaming.
    fn stream(&self) -> Result<EventStream<'_>, CoreError>;
}

/// Error from looking up or building a plugin.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum PluginError {
    /// No plugin of that name in the group.
    #[error("no {group} plugin named {name:?}; have {available:?}")]
    Unknown {
        /// Plugin group.
        group: &'static str,
        /// Requested name.
        name: String,
        /// Registered names.
        available: Vec<String>,
    },
    /// The factory rejected its config.
    #[error("{group} plugin {name:?}: {message}")]
    Config {
        /// Plugin group.
        group: &'static str,
        /// Plugin name.
        name: String,
        /// Why.
        message: String,
    },
}

/// What a factory returns. Use [`PluginError::Config`] for bad settings,
/// or [`config_error`] as a shortcut.
pub type FactoryResult<T> = Result<Box<T>, String>;

type Factory<T> = Box<dyn Fn(&PluginConfig) -> FactoryResult<T> + Send + Sync>;

/// Shortcut for a factory's error message.
pub fn config_error<T: ?Sized>(message: impl fmt::Display) -> FactoryResult<T> {
    Err(message.to_string())
}

/// Named factories for one kind of plugin.
pub struct Group<T: ?Sized> {
    name: &'static str,
    items: BTreeMap<String, Factory<T>>,
}

impl<T: ?Sized> Group<T> {
    fn new(name: &'static str) -> Self {
        Self { name, items: BTreeMap::new() }
    }

    /// Adds or replaces a plugin.
    pub fn register(
        &mut self,
        name: impl Into<String>,
        factory: impl Fn(&PluginConfig) -> FactoryResult<T> + Send + Sync + 'static,
    ) {
        self.items.insert(name.into(), Box::new(factory));
    }

    /// Builds a plugin with no config.
    pub fn get(&self, name: &str) -> Result<Box<T>, PluginError> {
        self.get_with(name, &PluginConfig::Null)
    }

    /// Builds a plugin from `config`.
    pub fn get_with(&self, name: &str, config: &PluginConfig) -> Result<Box<T>, PluginError> {
        let factory = self.items.get(name).ok_or_else(|| PluginError::Unknown {
            group: self.name,
            name: name.to_owned(),
            available: self.names().map(str::to_owned).collect(),
        })?;
        factory(config).map_err(|message| PluginError::Config { group: self.name, name: name.to_owned(), message })
    }

    /// Registered names, sorted.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.items.keys().map(String::as_str)
    }

    /// Whether `name` is registered.
    pub fn contains(&self, name: &str) -> bool {
        self.items.contains_key(name)
    }
}

impl<T: ?Sized> fmt::Debug for Group<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Group").field("name", &self.name).field("items", &self.items.keys()).finish()
    }
}

/// All plugin groups. Build one per application.
#[derive(Debug)]
pub struct Registry {
    /// Readers of customer inputs.
    pub ingest: Group<dyn IngestPlugin>,
    /// Layout generators.
    pub layout_solvers: Group<dyn LayoutSolver>,
    /// Queue dispatch rules.
    pub dispatchers: Group<dyn Dispatcher>,
    /// Answers to condition alarms.
    pub maintenance_policies: Group<dyn MaintenancePolicy>,
    /// Scene exporters.
    pub viewers: Group<dyn ViewerBackend>,
    /// Real-fab event sources.
    pub live_sources: Group<dyn LiveSource>,
}

impl Registry {
    /// A registry with no plugins.
    pub fn new() -> Self {
        Self {
            ingest: Group::new("ingest"),
            layout_solvers: Group::new("layout_solvers"),
            dispatchers: Group::new("dispatchers"),
            maintenance_policies: Group::new("maintenance_policies"),
            viewers: Group::new("viewers"),
            live_sources: Group::new("live_sources"),
        }
    }
}

impl Default for Registry {
    fn default() -> Self {
        Self::new()
    }
}
