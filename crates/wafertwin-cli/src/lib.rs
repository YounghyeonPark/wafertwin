//! The end-to-end run of `examples/minifab/run.py`, in Rust:
//! requirements -> capacity (unless the spec fixes `tool_groups`) -> layout -> AMHS -> simulation (with breakdowns)
//! -> sensor data -> KPIs -> 3D.
//!
//! Outputs in the output directory: `tool_groups.json`, `layout.json`,
//! `events.jsonl` (incl. failures, repairs, alarms), `sensors.csv`,
//! `sensors_trace.csv`, `sensor_catalog.json`, `kpis.json`, `fab.usda`,
//! `scene.json`. With [`Format::Parquet`] the events and readings go to
//! `events.parquet`, `sensors.parquet` and `sensors_trace.parquet` instead. Their text is what the Python reference writes, except that
//! line ends are `\n` on every platform (the CSVs use `\r\n`, as Python's
//! `csv` module does) and the layout has the overlap fix of wafertwin-layout.
//!
//! The binary `wafertwin` (`cargo install wafertwin-cli`) wraps
//! [`run_example`] (`wafertwin run`) and [`tune_release`] (`wafertwin
//! tune`). From Rust:
//!
//! ```no_run
//! use std::path::Path;
//! use wafertwin_cli::{Control, Format, Options, run_example, tune_release};
//!
//! let spec = Path::new("examples/minifab/fabspec.json");
//! let opts = Options::default().with(|o| {
//!     o.horizon_h = 24.0 * 30.0;
//!     o.format = Format::Parquet;
//! });
//! let summary = run_example(spec, Path::new("out"), &opts)?;
//! println!("{} lots shipped", summary.kpis.lots_shipped);
//!
//! // the tightest workload limit that ships at least 99 % as many lots
//! let tuned = tune_release(spec, &opts, Control::Workload, 0.01, 0.05, &mut |_| {})?;
//! println!("{:?}", tuned.tightest.map(|t| t.limit));
//! # Ok::<(), wafertwin_cli::BoxError>(())
//! ```

use std::collections::BTreeMap;
use std::error::Error;
use std::path::{Path, PathBuf};

use wafertwin_amhs::{add_intrabay, add_lane_stockers, add_stocker, build_loop};
use wafertwin_analytics::{FailureLog, Kpi, Kpis, PmOverlap};
use wafertwin_core::plugins::{ExportContext, SolveContext};
use wafertwin_core::{
    AmhsGraph, BatchPolicy, BayBuffer, CoreError, EventKind, Layout, RailBlocking, Registry, ReleaseControl, Scenario,
    SimEvent, write_jsonl,
};
use wafertwin_layout::{BayGridSolver, export_usda, generate_with};
use wafertwin_numeric::py_json::{self, Style};
use wafertwin_numeric::py_repr;
use wafertwin_parquet::{EventWriter, for_each_event, write_events, write_readings_indexed};
use wafertwin_sensors::{
    Context, Sampling, SensorIndex, check, sensor_catalog, sensors_for, tool_equipment, write_csv,
};
use wafertwin_sim::SimInput;

mod break_even;
mod cases;
mod downtime;
mod fit;
mod joint;
mod joint_worth;
mod keep_up;
mod load_curve;
mod pm;
pub use break_even::{BreakEven, BreakEvenAt, BreakEvenOptions, BreakEvenTrial, break_even};
pub use cases::{EquipmentCase, Verdict};
pub use downtime::{
    BudgetPoint, Cause, Combo, ConfirmedSet, Downtime, DowntimeCost, DowntimeOptions, Gain, GreedyStep, ImproveOptions,
    Improvement, Lever, Objective, PriceCase, PriceShare, RefineStep, Refined, SetGain, TrimmedSet, TunedSet,
    WorthPoint, downtime_costs, improve_line, parse_combo,
};
pub use fit::{
    FitRun, Fitted, GroupPms, KeyFit, fit_events, fit_logs, fitted_equipment, planned_equipment, pm_clock_of,
    read_event_file, read_failure_log,
};
pub use joint::{JointConfirmed, JointRound, JointTrial, JointTuned, JointTuning, tune_joint};
pub use joint_worth::JointWorth;
pub use keep_up::{KeepUp, KeptUp, RateRun, RateTrial, keep_up};
pub use load_curve::{
    AS_GIVEN, LineOverlaps, LoadCurve, LoadCurves, LoadLine, LoadPoint, Paired, curve_pm_overlaps, load_curve,
};
pub use pm::{Knob, PmTrial, PmTuned, PmTuning, scale_campaigns, scale_pm, tune_pm};

/// Any error of the pipeline, with the step it happened in.
pub type BoxError = Box<dyn Error + Send + Sync>;

/// File format of the events and sensor readings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Format {
    /// `events.jsonl` and `sensors*.csv`, as `run.py` writes them.
    #[default]
    Text,
    /// `events.parquet` and `sensors*.parquet` (wafertwin-parquet).
    Parquet,
}

/// Settings of a run (the parameters of `run.py`'s `main`).
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct Options {
    /// Simulated hours.
    pub horizon_h: f64,
    /// Whether tools break down.
    pub failures: bool,
    /// Sampling period of `sensors.csv`.
    pub sensor_period_min: f64,
    /// Seed of all random streams.
    pub seed: u64,
    /// Planned utilization for the capacity plan.
    pub target_utilization: f64,
    /// Use this layout instead of solving one (e.g. Python's, to compare outputs).
    pub layout: Option<Layout>,
    /// Format of events and readings.
    pub format: Format,
    /// Only the first hours go into `scene.json` (whole run when `None`).
    pub scene_hours: Option<f64>,
    /// Vehicle contention with this many AMHS vehicles (`None`: travel time only, 10 vehicles drawn).
    pub vehicles: Option<u32>,
    /// A stocker `STOCKER` 5 m before the first bay: lots start and ship there.
    pub stocker: bool,
    /// Intrabay rails: a rail down each bay's aisle and a load port per tool.
    pub intrabay: bool,
    /// Rail blocking at this vehicle spacing in metres (needs `vehicles`).
    pub rail_blocking_m: Option<f64>,
    /// With rail blocking: ports on the main line, loading vehicles block it.
    pub ports_on_line: bool,
    /// Layout solver (`bay-grid`, `bay-rows`, `bay-spine`); it gets the lot flows between tool groups.
    pub solver: String,
    /// Rows of bays for `bay-rows` and `bay-spine`: a number, `fewest` or
    /// `best` (`None`: as few as the width allows).
    pub layout_rows: Option<String>,
    /// Batch policy (`max_wait` or `look_ahead`).
    pub batch_policy: BatchPolicy,
    /// Steps look-ahead batching looks back ([`Scenario::look_ahead_steps`]).
    pub look_ahead_steps: u32,
    /// Weight of the lots' waiting in look-ahead batching ([`Scenario::batch_wait_weight`]).
    pub batch_wait_weight: f64,
    /// Dispatching rule for every tool group (`None`: each group's own).
    pub dispatch_rule: Option<String>,
    /// CONWIP release control: at most this many lots in the line.
    pub conwip: Option<u32>,
    /// Workload release: at most this many hours of work per bottleneck tool not yet started there.
    pub bottleneck_h: Option<f64>,
    /// The bottleneck tool group for `bottleneck_h` (`None`: the highest planned utilization).
    pub bottleneck: Option<String>,
    /// Bay buffers of this many lots per tool, with a buffer stocker in the middle of each AMHS lane.
    pub bay_buffer: Option<u32>,
    /// With bay buffers: lots a stocker holds (0: no limit).
    pub stocker_lots: u32,
    /// With bay buffers: minutes a stocker's crane takes per store or retrieve.
    pub stocker_handling_min: f64,
    /// With bay buffers: cranes per stocker.
    pub stocker_cranes: u32,
    /// With bay buffers: lots for a full bay wait where they are (no buffer stockers).
    pub hold_at_origin: bool,
    /// With `hold_at_origin`: lots a tool's port holds (0: no limit); a full port blocks the tool.
    pub port_lots: u32,
    /// A SMAT2022 workbook: its bays, tool placements and OHT network
    /// replace the layout solver and the generated rails.
    pub smat: Option<PathBuf>,
    /// Stream the events (needs [`Format::Parquet`]): the simulator writes
    /// them to a temporary Parquet file and keeps only what the sensors
    /// need; a second pass over the file merges the alarms in and computes
    /// the KPIs. The same outputs with a fraction of the memory.
    pub stream: bool,
    /// Write the sensor alarms to their own file (`alarms.parquet` or
    /// `alarms.jsonl`, in time order) instead of merging them into the events
    /// file, which then holds only the simulator's events. A streamed run
    /// then writes its events once, without a second pass.
    pub alarms_apart: bool,
    /// Super hot lots hold a tool at their next step from their track-in
    /// at the current one ([`Scenario::reserve_ahead`]).
    pub reserve_ahead: bool,
    /// PM phases spread over each group's tools ([`Scenario::pm_stagger`]).
    pub pm_stagger: bool,
    /// PMs only at stops of the whole line, every so many hours ([`Scenario::pm_window_h`]).
    pub pm_window_h: Option<f64>,
    /// Lots for a tool in another bay ride on to that bay after track-in
    /// ([`Scenario::deliver_to_tool_bay`]).
    pub deliver_to_tool_bay: bool,
    /// Lots go to the bay of a free tool of a group standing in several bays
    /// ([`Scenario::send_to_free_tool`]).
    pub send_to_free_tool: bool,
    /// Lots are bound to a tool at their move's start ([`Scenario::pre_dispatch`]).
    pub pre_dispatch: bool,
    /// Vehicles of each bay's own on its intrabay rail ([`Scenario::intrabay_vehicles`]; 0: none).
    pub intrabay_vehicles: u32,
    /// Intrabay blocking spacing in metres ([`Scenario::intrabay_blocking`]; `None`: none).
    pub intrabay_blocking_m: Option<f64>,
    /// With it, load ports stand on the intrabay rail ([`RailBlocking::ports_on_line`]).
    pub intrabay_ports_on_line: bool,
    /// Two-way rails are one track on the main line ([`RailBlocking::single_track`]).
    pub single_track: bool,
    /// The same on the intrabay rails.
    pub intrabay_single_track: bool,
    /// Lanes on every main-line edge ([`RailBlocking::lanes`]).
    pub lanes: u32,
    /// The same on the intrabay rails.
    pub intrabay_lanes: u32,
    /// Lanes on the edges where vehicles load at a port
    /// ([`wafertwin_amhs::widen_at_ports`]; `None`: as every edge).
    pub port_lanes: Option<u32>,
    /// Vehicle acceleration in m/s² ([`AmhsGraph::vehicle_accel_m_s2`]);
    /// `None` keeps the graph's (an SMAT2022 workbook's, else none).
    pub vehicle_accel_m_s2: Option<f64>,
    /// Vehicle deceleration in m/s², with `vehicle_accel_m_s2` (`None`: the acceleration).
    pub vehicle_decel_m_s2: Option<f64>,
    /// A fixed transport time in minutes instead of the AMHS travel times
    /// ([`Scenario::transport_min`]).
    pub transport_min: Option<f64>,
    /// With `transport_min`: each move takes a uniform time within it +/- this.
    pub transport_offset_min: f64,
    /// Equipment types replacing the spec's of the same id (e.g. the PMs
    /// `tune-pm` found), after the capacity plan: tool counts stay as
    /// planned with the spec's types.
    pub equipment: BTreeMap<String, wafertwin_core::EquipmentType>,
    /// Every product's wafer starts times this, after the capacity plan and
    /// layout: the line as planned for the spec, loaded more or less
    /// (default 1).
    pub release_factor: f64,
}

impl Options {
    /// Returns the value after `f` changed it (the type is `#[non_exhaustive]`).
    #[must_use]
    pub fn with(mut self, f: impl FnOnce(&mut Self)) -> Self {
        f(&mut self);
        self
    }
}

impl Default for Options {
    fn default() -> Self {
        Self {
            horizon_h: 24.0 * 14.0,
            failures: true,
            sensor_period_min: 5.0,
            seed: 0,
            target_utilization: 0.85,
            layout: None,
            format: Format::Text,
            scene_hours: None,
            vehicles: None,
            stocker: false,
            intrabay: false,
            rail_blocking_m: None,
            ports_on_line: false,
            solver: BayGridSolver::NAME.into(),
            layout_rows: None,
            batch_policy: BatchPolicy::MaxWait,
            look_ahead_steps: 1,
            batch_wait_weight: 0.0,
            dispatch_rule: None,
            conwip: None,
            bottleneck_h: None,
            bottleneck: None,
            bay_buffer: None,
            stocker_lots: 0,
            stocker_handling_min: 0.0,
            stocker_cranes: 1,
            hold_at_origin: false,
            port_lots: 0,
            smat: None,
            stream: false,
            alarms_apart: false,
            reserve_ahead: false,
            pm_stagger: false,
            pm_window_h: None,
            release_factor: 1.0,
            deliver_to_tool_bay: false,
            send_to_free_tool: false,
            pre_dispatch: false,
            intrabay_vehicles: 0,
            intrabay_blocking_m: None,
            intrabay_ports_on_line: false,
            single_track: false,
            intrabay_single_track: false,
            lanes: 1,
            intrabay_lanes: 1,
            port_lanes: None,
            vehicle_accel_m_s2: None,
            vehicle_decel_m_s2: None,
            transport_min: None,
            transport_offset_min: 0.0,
            equipment: BTreeMap::new(),
        }
    }
}

/// Equipment types from a JSON object (id -> equipment type), as
/// `tune-pm --out` writes it; each is validated and must carry its key as id.
pub fn equipment_from_json(text: &str) -> Result<BTreeMap<String, wafertwin_core::EquipmentType>, BoxError> {
    let map: BTreeMap<String, serde_json::Value> = serde_json::from_str(text)?;
    let mut out = BTreeMap::new();
    for (id, v) in map {
        let eq: wafertwin_core::EquipmentType =
            wafertwin_core::from_value(v).map_err(|e| format!("equipment {id}: {e}"))?;
        if eq.id != id {
            return Err(format!("equipment {id}: its id is {}", eq.id).into());
        }
        out.insert(id, eq);
    }
    Ok(out)
}

/// What a run produced, for the report.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct Summary {
    /// Tools in all groups.
    pub tools: u32,
    /// Tool groups.
    pub groups: usize,
    /// The layout's constraint violations.
    pub layout_issues: Vec<String>,
    /// Consistency problems of the fab spec.
    pub spec_issues: Vec<String>,
    /// Rows of `sensors.csv`.
    pub readings: usize,
    /// Rows of `sensors_trace.csv`.
    pub trace_readings: usize,
    /// Alarm events.
    pub alarms: usize,
    /// The KPIs.
    pub kpis: Kpis,
    /// Groups whose tools do their PMs at the same time
    /// ([`wafertwin_analytics::PmOverlap::is_clustered`]).
    pub pm_overlaps: Vec<PmOverlap>,
    /// Whether the PM phases were spread ([`Options::pm_stagger`]).
    pub pm_stagger: bool,
    /// Hours between the stops for PMs ([`Options::pm_window_h`]).
    pub pm_window_h: Option<f64>,
    /// Output directory.
    pub out: PathBuf,
}

fn registry() -> Registry {
    let mut r = Registry::new();
    wafertwin_ingest::register(&mut r);
    wafertwin_layout::register(&mut r);
    wafertwin_sim::register(&mut r);
    wafertwin_viewer::register(&mut r);
    r
}

fn step<T, E: Into<BoxError>>(what: &str, r: Result<T, E>) -> Result<T, BoxError> {
    r.map_err(|e| format!("{what}: {}", e.into()).into())
}

fn write(path: &Path, text: &str) -> Result<(), BoxError> {
    std::fs::write(path, text).map_err(|e| CoreError::io(path, e).into())
}

/// What a run simulates: everything before the simulation.
struct Setup {
    registry: Registry,
    fab: wafertwin_ingest::FabInputs,
    scenario: Scenario,
    groups: Vec<wafertwin_core::ToolGroup>,
    line: Layout,
    rails: AmhsGraph,
    amhs_issues: Vec<String>,
}

impl Setup {
    fn input<'a>(&'a self, scenario: &'a Scenario) -> SimInput<'a> {
        self.input_with(scenario, &self.fab.equipment)
    }

    /// The input with other equipment types (PMs tuned, say).
    fn input_with<'a>(
        &'a self,
        scenario: &'a Scenario,
        equipment: &'a BTreeMap<String, wafertwin_core::EquipmentType>,
    ) -> SimInput<'a> {
        {
            let mut v =
                SimInput::new(&self.fab.products, &self.fab.routes, &self.groups, &self.line, scenario, equipment);
            v.amhs = Some(&self.rails);
            v.recipes = &self.fab.recipes;
            v
        }
    }
}

/// Runs the whole chain for the fab spec at `spec` and writes the outputs into `out`.
pub fn run_example(spec: &Path, out: &Path, opts: &Options) -> Result<Summary, BoxError> {
    if opts.stream && opts.format != Format::Parquet {
        return Err("streaming needs the Parquet format".into());
    }
    let s = setup(spec, opts)?;
    let input = s.input(&s.scenario);
    let Setup { registry, fab, scenario, groups, line, rails, amhs_issues } = &s;
    let amhs_issues = amhs_issues.clone();
    step("output directory", std::fs::create_dir_all(out))?;
    let part = out.join("events.parquet.part");
    let tools = tool_equipment(line, groups, &fab.equipment);
    let tool_group: BTreeMap<String, String> =
        line.placements.iter().map(|p| (p.tool_id.clone(), p.tool_group.clone())).collect();
    // streamed with alarms apart: KPIs and the scene window in the same pass
    let mut kpi = Kpi::new(Some(&tool_group));
    let mut scene = Vec::new();
    let mut log = FailureLog::default();
    // streaming: no events held, only what the sensors need from them
    let (events, index) = if opts.stream {
        let mut also = |e: &SimEvent| -> Result<(), BoxError> {
            log.push(e);
            if opts.alarms_apart {
                kpi.push(e)?;
                if opts.scene_hours.is_none_or(|h| e.t <= h * 60.0) {
                    scene.push(e.clone());
                }
            }
            Ok(())
        };
        (Vec::new(), step("events", stream_events(input, registry, &part, SensorIndex::new(&tools), &mut also))?)
    } else {
        let events = step("simulation", wafertwin_sim::run(input, registry))?;
        events.iter().for_each(|e| log.push(e));
        let index = (opts.format == Format::Parquet).then(|| SensorIndex::of(&events, &tools));
        (events, index.unwrap_or_else(|| SensorIndex::new(&tools)))
    };
    let pm_overlaps = clustered(&[log], Some(&tool_group))?;
    let ctx = Context::new(fab.routes_in_order(), fab.recipes.clone(), fab.tool_settings.clone());
    let mut spec_issues = step("spec check", check(&ctx, &fab.equipment, tools.keys().map(String::as_str)))?;
    spec_issues.extend(wafertwin_capacity::recipe_time_issues(&fab.products, &fab.routes, &fab.recipes));
    // whole horizon at the scenario period: long-term trends, failures, RUL labels
    let sampling = {
        let mut v = Sampling::default();
        v.period_min = scenario.sensor_period_min;
        v.seed = scenario.seed;
        v
    };
    let sensors = |name: &str, sampling: &Sampling| match opts.format {
        Format::Text => {
            write_csv(&out.join(format!("{name}.csv")), &events, &tools, sampling, &ctx).map_err(BoxError::from)
        }
        Format::Parquet => write_readings_indexed(&out.join(format!("{name}.parquet")), &index, &tools, sampling, &ctx)
            .map_err(BoxError::from),
    };
    let (readings, alarms) = step("sensors", sensors("sensors", &sampling))?;
    // a 6-hour window at 6-second sampling: recipe phases and transients within each step
    let trace_start = (96.0 * 60.0f64).min(opts.horizon_h * 60.0 / 2.0);
    let trace = {
        let mut v = sampling;
        v.period_min = 0.1;
        v.start_min = trace_start;
        v.end_min = Some(trace_start + 6.0 * 60.0);
        v
    };
    let (trace_readings, _) = step("sensor trace", sensors("sensors_trace", &trace))?;
    let catalog = step("sensor catalog", sensor_catalog(&tools, scenario.seed))?;
    write(&out.join("sensor_catalog.json"), &py_json::to_string(&catalog, Style::Indent(2))?)?;

    let n_alarms = alarms.len();
    let allowance = wafertwin_sim::due_allowances(&fab.products, &fab.routes);
    let mut alarms = alarms;
    if opts.alarms_apart {
        alarms.sort_by(|a, b| a.t.total_cmp(&b.t)); // stable, as merge_alarms
        match opts.format {
            Format::Text => step("alarms", write_jsonl(&alarms, &out.join("alarms.jsonl")))?,
            Format::Parquet => step("alarms", write_events(&out.join("alarms.parquet"), &alarms))?,
        };
    }
    let (kpis, events) = if opts.stream && opts.alarms_apart {
        drop(events);
        step("events", std::fs::rename(&part, out.join("events.parquet")))?;
        // KPIs do not depend on where the alarms come in the order
        for a in &alarms {
            step("KPIs", kpi.push(a))?;
        }
        let window = alarms.into_iter().filter(|a| opts.scene_hours.is_none_or(|h| a.t <= h * 60.0)).collect();
        (step("KPIs", kpi.finish_with_delivery(due_of(&allowance)))?, merge_alarms(scene, window))
    } else if opts.stream {
        drop(events);
        let (kpi, scene) = step(
            "events",
            merge_streamed(&part, alarms, &out.join("events.parquet"), Kpi::new(Some(&tool_group)), opts.scene_hours),
        )?;
        step("events", std::fs::remove_file(&part))?;
        (step("KPIs", kpi.finish_with_delivery(due_of(&allowance)))?, scene)
    } else {
        let write_all = |events: &[SimEvent]| match opts.format {
            Format::Text => step("events", write_jsonl(events, &out.join("events.jsonl"))),
            Format::Parquet => step("events", write_events(&out.join("events.parquet"), events)),
        };
        if opts.alarms_apart {
            write_all(&events)?;
        }
        let events = merge_alarms(events, alarms);
        let kpis = step("KPIs", wafertwin_analytics::with_delivery(&events, Some(&tool_group), due_of(&allowance)))?;
        if !opts.alarms_apart {
            write_all(&events)?;
        }
        (kpis, events)
    };

    write(&out.join("tool_groups.json"), &py_json::to_string(&groups, Style::Indent(2))?)?;
    write(&out.join("layout.json"), &serde_json::to_string_pretty(&line)?)?;
    write(&out.join("kpis.json"), &wafertwin_analytics::to_json(&kpis))?;
    let sensors_of = |eq: &_| sensors_for(Some(eq)).map_err(|e| e.to_string());
    step("USD", export_usda(line, &out.join("fab.usda"), &fab.equipment, Some(rails), Some(&sensors_of)))?;
    let viewer = step("viewer", registry.viewers.get(wafertwin_viewer::WebViewer::NAME))?;
    step(
        "viewer",
        viewer.export(line, scene_events(&events, opts.scene_hours), out, &{
            let mut v = ExportContext::default();
            v.equipment = &fab.equipment;
            v.amhs = Some(rails);
            v
        }),
    )?;

    Ok(Summary {
        tools: groups.iter().map(|g| g.count).sum(),
        groups: groups.len(),
        layout_issues: line.issues.iter().cloned().chain(amhs_issues).collect(),
        spec_issues,
        readings,
        trace_readings,
        alarms: n_alarms,
        kpis,
        pm_overlaps,
        pm_stagger: scenario.pm_stagger,
        pm_window_h: scenario.pm_window_h,
        out: out.to_owned(),
    })
}

fn setup(spec: &Path, opts: &Options) -> Result<Setup, BoxError> {
    let registry = registry();
    let mut fab = step("ingest", wafertwin_ingest::load(spec, None, &registry))?;
    let scenario = {
        let mut v_ = Scenario::new("base");
        v_.horizon_h = opts.horizon_h;
        v_.failures = opts.failures;
        v_.sensor_period_min = opts.sensor_period_min;
        v_.seed = opts.seed;
        v_.vehicle_contention = opts.vehicles.is_some();
        v_.rail_blocking = opts.rail_blocking_m.map(|spacing_m| {
            let mut v = RailBlocking::default();
            v.spacing_m = spacing_m;
            v.ports_on_line = opts.ports_on_line;
            v.single_track = opts.single_track;
            v.lanes = opts.lanes;
            v
        });
        v_.bay_buffer = opts.bay_buffer.map(|lots_per_tool| {
            let mut v = BayBuffer::default();
            v.lots_per_tool = lots_per_tool;
            v.stocker_lots = opts.stocker_lots;
            v.handling_min = opts.stocker_handling_min;
            v.cranes = opts.stocker_cranes;
            v.hold_at_origin = opts.hold_at_origin;
            v.port_lots = opts.port_lots;
            v
        });
        v_.batch_policy = opts.batch_policy;
        v_.look_ahead_steps = opts.look_ahead_steps;
        v_.batch_wait_weight = opts.batch_wait_weight;
        v_.release_control = (opts.conwip.is_some() || opts.bottleneck_h.is_some()).then(|| {
            let mut v = ReleaseControl::default();
            v.wip_lots = opts.conwip;
            v.bottleneck_h = opts.bottleneck_h;
            v.bottleneck = opts.bottleneck.clone();
            v
        });
        v_.reserve_ahead = opts.reserve_ahead;
        v_.pm_stagger = opts.pm_stagger;
        v_.pm_window_h = opts.pm_window_h;
        v_.deliver_to_tool_bay = opts.deliver_to_tool_bay;
        v_.send_to_free_tool = opts.send_to_free_tool;
        v_.pre_dispatch = opts.pre_dispatch;
        v_.intrabay_vehicles = opts.intrabay_vehicles;
        v_.intrabay_blocking = opts.intrabay_blocking_m.map(|spacing_m| {
            let mut v = RailBlocking::default();
            v.spacing_m = spacing_m;
            v.ports_on_line = opts.intrabay_ports_on_line;
            v.single_track = opts.intrabay_single_track;
            v.lanes = opts.intrabay_lanes;
            v
        });
        v_.transport_min = opts.transport_min;
        v_.transport_offset_min = opts.transport_offset_min;
        v_
    };
    step("scenario", wafertwin_core::Validate::validate(&scenario))?;
    // fixed tool counts (e.g. SMT2020) replace the capacity plan
    let mut groups = if fab.tool_groups.is_empty() {
        step("capacity", wafertwin_capacity::plan(&fab.products, &fab.routes, &fab.equipment, opts.target_utilization))?
    } else {
        fab.tool_groups.clone()
    };
    if let Some(rule) = &opts.dispatch_rule {
        for g in &mut groups {
            g.dispatch_rule.clone_from(rule);
        }
    }
    let flows = step("flows", wafertwin_capacity::group_flows(&fab.products, &fab.routes))?;
    let smat = match &opts.smat {
        Some(path) => {
            if opts.layout.is_some() || opts.stocker || opts.intrabay {
                return Err("a SMAT2022 workbook brings its layout, stockers and intrabay rails".into());
            }
            Some(step("SMAT2022", wafertwin_ingest::smat2022::read(path))?)
        }
        None => None,
    };
    let mut smat_notes = Vec::new();
    let line = match (&opts.layout, &smat) {
        (_, Some(s)) => {
            let mut line = s.layout.clone();
            smat_notes = place_unplaced(&mut line, &groups, &fab.routes);
            line
        }
        (Some(l), None) => l.clone(),
        (None, None) => step(
            "layout",
            generate_with(
                &groups,
                &fab.site,
                &opts.solver,
                &opts.layout_rows.as_deref().map_or(serde_json::Value::Null, |r| match r.parse::<u64>() {
                    Ok(n) => serde_json::json!({ "rows": n }),
                    Err(_) => serde_json::json!({ "rows": r }),
                }),
                &registry,
                &{
                    let mut v = SolveContext::default();
                    v.equipment = &fab.equipment;
                    v.flows = &flows;
                    v
                },
            ),
        )?,
    };
    let mut amhs_issues = Vec::new();
    let mut rails = match &smat {
        Some(s) => {
            amhs_issues.extend(s.notes.iter().chain(&smat_notes).map(|n| format!("smat: {n}")));
            for g in &groups {
                let placed = line.placements.iter().filter(|p| p.tool_group == g.id).count();
                if placed != g.count as usize {
                    amhs_issues.push(format!("smat: tool group {} has {} tools, {placed} placed", g.id, g.count));
                }
            }
            {
                let mut v = s.amhs.clone();
                v.vehicles = opts.vehicles.unwrap_or(s.amhs.vehicles);
                v
            }
        }
        None => build_loop(&line, 3.0, opts.vehicles.unwrap_or(10)),
    };
    if opts.vehicle_accel_m_s2.is_some() {
        rails.vehicle_accel_m_s2 = opts.vehicle_accel_m_s2;
        rails.vehicle_decel_m_s2 = opts.vehicle_decel_m_s2;
        step("vehicle acceleration", wafertwin_core::Validate::validate(&rails))?;
    }
    if opts.stocker {
        let x = line.bays.iter().map(|b| b.x_m + b.width_m / 2.0).fold(f64::INFINITY, f64::min) - 5.0;
        rails = step("stocker", add_stocker(&rails, "STOCKER", x))?;
    }
    if opts.bay_buffer.is_some() && !opts.hold_at_origin && smat.is_none() {
        rails = step("buffer stockers", add_lane_stockers(&rails, "BUFFER"))?;
    }
    if opts.intrabay {
        let with = add_intrabay(&rails, &line, &groups, &fab.equipment);
        amhs_issues = with.issues.into_iter().map(|i| format!("amhs: {i}")).collect();
        rails = with.graph;
    }
    if let Some(n) = opts.port_lanes {
        rails = wafertwin_amhs::widen_at_ports(&rails, n);
    }
    for (id, eq) in &opts.equipment {
        if !fab.equipment.contains_key(id) {
            return Err(format!("equipment {id}: not an equipment type of the spec").into());
        }
        step("equipment", wafertwin_core::Validate::validate(eq))?;
        fab.equipment.insert(id.clone(), eq.clone());
    }
    if opts.release_factor != 1.0 {
        if !(opts.release_factor.is_finite() && opts.release_factor > 0.0) {
            return Err(format!("release factor {}: must be positive", opts.release_factor).into());
        }
        for p in &mut fab.products {
            p.wafer_starts_per_month *= opts.release_factor;
        }
    }
    Ok(Setup { registry, fab, scenario, groups, line, rails, amhs_issues })
}

/// Places the tool groups a given layout lacks (SMT2020's `Delay` groups,
/// which stand for waiting, not tools) in the bay of the group most often
/// run just before them: a lot waits near the tool it left. Their tools are
/// `{group}-{nn}` at that bay's centre. Returns a note per group placed.
pub fn place_unplaced(
    line: &mut wafertwin_core::Layout,
    groups: &[wafertwin_core::ToolGroup],
    routes: &BTreeMap<String, wafertwin_core::Route>,
) -> Vec<String> {
    // the simulator's bay of a group: its last placement's
    let mut bay_of: BTreeMap<String, String> = BTreeMap::new();
    for p in &line.placements {
        bay_of.insert(p.tool_group.clone(), p.bay.clone());
    }
    let mut notes = Vec::new();
    let unplaced: Vec<_> = groups.iter().filter(|g| !bay_of.contains_key(&g.id)).collect();
    for g in unplaced {
        let mut before: BTreeMap<&str, usize> = BTreeMap::new();
        for r in routes.values() {
            for k in (0..r.steps.len()).filter(|&k| r.steps[k].tool_group == g.id) {
                if let Some(p) = r.steps[..k].iter().rev().find(|p| bay_of.contains_key(&p.tool_group)) {
                    *before.entry(&p.tool_group).or_default() += 1;
                }
            }
        }
        let Some((&prev, _)) = before.iter().max_by_key(|(name, n)| (**n, std::cmp::Reverse(**name))) else {
            notes.push(format!("tool group {} is not placed and follows no placed group", g.id));
            continue;
        };
        let (prev, bay) = (prev.to_string(), bay_of[prev].clone());
        let (x, y) = line
            .bays
            .iter()
            .find(|b| b.id == bay)
            .map_or((0.0, 0.0), |b| (b.x_m + b.width_m / 2.0, b.y_m + b.length_m / 2.0));
        for k in 1..=g.count {
            line.placements.push({
                let mut v = wafertwin_core::Placement::default();
                v.tool_id = format!("{}-{k:02}", g.id);
                v.tool_group = g.id.clone();
                v.bay = bay.clone();
                v.x_m = x;
                v.y_m = y;
                v.rotation_deg = 0.0;
                v
            });
        }
        notes.push(format!(
            "tool group {} ({} places) is not in the layout: placed in bay {bay}, after {prev}",
            g.id, g.count
        ));
        bay_of.insert(g.id.clone(), bay);
    }
    notes
}

/// Runs the simulation into the events file `path`, handing each event to
/// `also`; returns `index` with every event pushed, finished.
fn stream_events(
    input: SimInput<'_>,
    registry: &Registry,
    path: &Path,
    mut index: SensorIndex,
    also: &mut dyn FnMut(&SimEvent) -> Result<(), BoxError>,
) -> Result<SensorIndex, BoxError> {
    let mut w = EventWriter::create(path)?;
    let mut failed: Option<BoxError> = None;
    let run = wafertwin_sim::run_with(input, registry, &mut |batch| {
        for e in batch.drain(..) {
            if failed.is_none() {
                failed = w.push(&e).err().map(BoxError::from).or_else(|| also(&e).err());
            }
            index.push(&e);
        }
    });
    run.map_err(|e| format!("simulation: {e}"))?;
    if let Some(e) = failed {
        return Err(e);
    }
    w.finish()?;
    index.finish();
    Ok(index)
}

/// The second pass of a streamed run: the events of `part` with `alarms`
/// merged in as [`merge_alarms`] does, written to `path` and pushed into
/// `kpi`; returns it and the events up to `scene_hours` (all without).
fn merge_streamed(
    part: &Path,
    mut alarms: Vec<SimEvent>,
    path: &Path,
    mut kpi: Kpi,
    scene_hours: Option<f64>,
) -> Result<(Kpi, Vec<SimEvent>), BoxError> {
    alarms.sort_by(|a, b| a.t.total_cmp(&b.t)); // stable
    let mut alarms = alarms.into_iter().peekable();
    let mut w = EventWriter::create(path)?;
    let mut scene = Vec::new();
    let mut emit = |e: SimEvent| -> Result<(), BoxError> {
        kpi.push(&e)?;
        w.push(&e)?;
        if scene_hours.is_none_or(|h| e.t <= h * 60.0) {
            scene.push(e);
        }
        Ok(())
    };
    for_each_event(part, |e| {
        // an alarm goes after the events up to its time
        while let Some(a) = alarms.next_if(|a| a.t < e.t) {
            emit(a)?;
        }
        emit(e)
    })?;
    for a in alarms {
        emit(a)?;
    }
    w.finish()?;
    Ok((kpi, scene))
}

/// A lot's due time from its product's flow allowance
/// ([`wafertwin_sim::due_allowances`]), for [`wafertwin_analytics::delivery`].
pub fn due_of(allowance: &BTreeMap<String, f64>) -> impl Fn(&str, f64) -> Option<f64> + '_ {
    |lot, release| wafertwin_sim::product_of_lot(lot).and_then(|p| allowance.get(p)).map(|a| release + a)
}

/// `events` (in time order, as the simulator returns them) with `alarms`
/// merged in: the same order as Python's stable `sorted(events + alarms)`,
/// alarms after events of the same time, without sorting millions of events.
/// In place: no second copy of the events (the vector grows by the alarms,
/// usually into the room it has).
pub fn merge_alarms(mut events: Vec<SimEvent>, mut alarms: Vec<SimEvent>) -> Vec<SimEvent> {
    if alarms.is_empty() {
        return events;
    }
    alarms.sort_by(|a, b| a.t.total_cmp(&b.t)); // stable
    // each alarm goes after the events up to its time
    let at: Vec<usize> = alarms.iter().map(|a| events.partition_point(|e| e.t.total_cmp(&a.t).is_le())).collect();
    let n = events.len();
    events.resize_with(n + alarms.len(), || SimEvent::new(0.0, wafertwin_core::EventKind::Alarm));
    // from the back: shift the events after an alarm's place up, then put it in
    let (mut i, mut w) = (n, events.len());
    for (a, pos) in alarms.into_iter().zip(at).rev() {
        while i > pos {
            i -= 1;
            w -= 1;
            events.swap(i, w);
        }
        w -= 1;
        events[w] = a;
    }
    events
}

/// The events (sorted by time) up to `hours`, or all of them.
pub fn scene_events(events: &[SimEvent], hours: Option<f64>) -> &[SimEvent] {
    match hours {
        Some(h) => &events[..events.partition_point(|e| e.t <= h * 60.0)],
        None => events,
    }
}

/// Python's `repr` of a list of strings.
fn py_str_list(items: &[String]) -> String {
    let quoted: Vec<String> = items
        .iter()
        .map(|s| {
            if s.contains('\'') && !s.contains('"') {
                format!("\"{s}\"")
            } else {
                format!("'{}'", s.replace('\\', "\\\\").replace('\'', "\\'"))
            }
        })
        .collect();
    format!("[{}]", quoted.join(", "))
}

/// `f"{n:,}"`
fn thousands(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

fn opt_repr(x: Option<f64>) -> String {
    x.map_or_else(|| "None".into(), py_repr)
}

/// The keys whose tools do their PMs at the same time, the most tool time lost
/// together first.
pub(crate) fn clustered(
    logs: &[FailureLog],
    key_of: Option<&BTreeMap<String, String>>,
) -> Result<Vec<PmOverlap>, BoxError> {
    let mut out = step("PMs", wafertwin_analytics::pm_overlaps_in(logs, key_of))?;
    out.retain(PmOverlap::is_clustered);
    // by chance a tool's fellows are in a PM for the share of time PMs take
    let lost = |o: &PmOverlap| o.together * o.expected;
    out.sort_by(|a, b| lost(b).total_cmp(&lost(a))); // stable
    Ok(out)
}

/// The equipment groups of the line that `spec` and `opts` give, with the levers
/// of `base` pulled as a search's own `base`, whose tools do their PMs at the same time, as in [`Summary::pm_overlaps`]: one simulation at
/// `opts.seed`, without one where no tool has a PM. What a search
/// ([`tune_pm`], [`improve_line`], ..) finds on such a line may not hold once
/// the PMs are spread ([`Options::pm_stagger`]), so ask before it.
pub fn line_pm_overlaps(spec: &Path, opts: &Options, base: &[(String, Lever)]) -> Result<Vec<PmOverlap>, BoxError> {
    let mut s = setup(spec, opts)?;
    downtime::with_base(&mut s, base)?;
    setup_pm_overlaps(&s)
}

/// [`line_pm_overlaps`] of a line set up.
pub(crate) fn setup_pm_overlaps(s: &Setup) -> Result<Vec<PmOverlap>, BoxError> {
    let has_pm = |eq: &wafertwin_core::EquipmentType| {
        !eq.pm.is_empty() || eq.tools.values().any(|t| t.pm.as_ref().is_some_and(|p| !p.is_empty()))
    };
    if !s.groups.iter().filter_map(|g| s.fab.equipment.get(&g.equipment_type)).any(has_pm) {
        return Ok(Vec::new());
    }
    let tool_group: BTreeMap<String, String> =
        s.line.placements.iter().map(|p| (p.tool_id.clone(), p.tool_group.clone())).collect();
    let mut log = FailureLog::default();
    let run = wafertwin_sim::run_with(s.input(&s.scenario), &s.registry, &mut |batch| {
        batch.drain(..).for_each(|e| log.push(&e));
    });
    run.map_err(|e| format!("simulation: {e}"))?;
    clustered(&[log], Some(&tool_group))
}

/// The warning that PMs come together, line by line; `advice` ends the first.
/// Empty without `overlaps`.
pub fn overlap_lines(overlaps: &[PmOverlap], advice: &str) -> Vec<String> {
    if overlaps.is_empty() {
        return Vec::new();
    }
    let n = overlaps.len();
    let mut lines = vec![format!(
        "warning: {n} group{} PMs on many tools at once, which can cost more than one tool after another; {advice}:",
        if n == 1 { " does its" } else { "s do their" }
    )];
    lines.extend(overlaps.iter().take(10).map(|o| {
        format!(
            "{:>24} up to {} of {} tools in a PM at once; during one, {:.0} % of the others are in one too ({:.0} % by chance)",
            o.key,
            o.most,
            o.tools,
            100.0 * o.together,
            100.0 * o.expected
        )
    }));
    if n > 10 {
        lines.push(format!("{:>24} and {} more", "", n - 10));
    }
    lines
}

/// The report `run.py` prints, line by line.
pub fn report(s: &Summary) -> Vec<String> {
    let k = &s.kpis;
    let mut lines: Vec<String> = s.spec_issues.iter().map(|i| format!("spec issue: {i}")).collect();
    let issues = if s.layout_issues.is_empty() { "none".to_string() } else { py_str_list(&s.layout_issues) };
    lines.push(format!("tools: {} in {} groups; layout issues: {issues}", s.tools, s.groups));
    lines.push(format!(
        "lots released {}, shipped {}, mean cycle time {} h, bottleneck {}",
        k.lots_released,
        k.lots_shipped,
        opt_repr(k.mean_cycle_time_h),
        k.bottleneck.as_deref().unwrap_or("None")
    ));
    if let Some(d) = &k.delivery {
        lines.push(format!(
            "on time {} of {} lots due ({} unshipped late), mean tardiness {} h, max lateness {} h",
            d.lots_on_time,
            d.lots_due,
            d.lots_late_unshipped,
            opt_repr(d.mean_tardiness_h),
            opt_repr(d.max_lateness_h)
        ));
        if d.products.len() > 1 {
            for p in &d.products {
                lines.push(format!(
                    "  {}: shipped {}, mean cycle time {} h, on time {} of {}",
                    p.product,
                    p.lots_shipped,
                    opt_repr(p.mean_cycle_time_h),
                    p.lots_on_time,
                    p.lots_due
                ));
            }
        }
    }
    if k.reworks.is_some() || k.queue_time_violations.is_some() {
        lines.push(format!(
            "reworks {}, critical queue time violations {}",
            k.reworks.unwrap_or(0),
            k.queue_time_violations.unwrap_or(0)
        ));
    }
    if let Some(n) = k.lots_scrapped {
        lines.push(format!("lots scrapped by failures {n}"));
    }
    if let Some(t) = &k.transport {
        lines.push(format!(
            "vehicles {}: {} moves, mean wait {} min (max {}), mean empty run {} min, utilization {}",
            t.vehicles,
            t.moves,
            opt_repr(t.mean_wait_min),
            opt_repr(t.max_wait_min),
            opt_repr(t.mean_empty_min),
            py_repr(t.vehicle_utilization)
        ));
        if let Some(b) = t.mean_blocked_min {
            lines.push(format!("rail blocking: mean {} min a move waiting for vehicles ahead", py_repr(b)));
        }
    }
    if let Some(ib) = &k.intrabay {
        lines.push(format!(
            "intrabay vehicles {}: {} rides, mean wait {} min (max {})",
            ib.vehicles,
            thousands(ib.moves),
            py_repr(ib.mean_wait_min),
            py_repr(ib.max_wait_min)
        ));
        if let Some(b) = ib.mean_blocked_min {
            lines.push(format!("intrabay blocking: mean {} min a ride waiting for vehicles ahead", py_repr(b)));
        }
    }
    lines.push(format!(
        "sensor readings {} (+ {} in the 6 h trace), alarms {}",
        thousands(s.readings),
        thousands(s.trace_readings),
        s.alarms
    ));
    lines.push("  group    tools  util  avail  fails  mttr_h  alarms  queue_min".into());
    for g in &k.groups {
        let mttr = g.mean_repair_h.map_or_else(|| "-".into(), py_repr);
        lines.push(format!(
            "  {:8} {:5}  {:.2}  {:.2}  {:5}  {mttr:>6}  {:6}  {:>9}",
            g.tool_group,
            g.tools,
            g.utilization,
            g.availability,
            g.failures,
            g.alarms,
            py_repr(g.mean_queue_min)
        ));
    }
    lines.extend(overlap_lines(
        // with stops for PMs they come together on purpose
        if s.pm_window_h.is_some() { &[] } else { &s.pm_overlaps },
        if s.pm_stagger { "although their phases were spread at the start" } else { "--pm-stagger spreads them" },
    ));
    lines.push(format!("wrote {}", s.out.display()));
    lines
}

/// The release control [`tune_release`] tunes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Control {
    /// CONWIP: lots in the line ([`Options::conwip`]).
    Conwip,
    /// Workload: hours of work per bottleneck tool ([`Options::bottleneck_h`]).
    Workload,
}

/// What [`tune_release_with`] searches, and how.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct Tuning {
    /// The limit to search.
    pub control: Control,
    /// Share of the lots shipped without control a limit may lose.
    pub max_loss: f64,
    /// Relative width of the final bracket (workload; CONWIP stops at one lot).
    pub tolerance: f64,
    /// Seeds per trial (`Options::seed` and the next ones): figures are
    /// means over them, and a limit ships enough when its mean does.
    pub seeds: u32,
    /// Most seeds a limit may get (0 or at most `seeds`: always `seeds`).
    /// Above `seeds`, a limit ships enough when the paired mean difference
    /// of lots shipped from the run without control (same seeds) is at
    /// least `-max_loss` of its mean; while the 95 % interval of that
    /// difference holds the threshold, both get `seeds` more seeds, up to
    /// `max_seeds` (then the mean decides).
    pub max_seeds: u32,
    /// Lots a limit must ship on average, instead of `1 - max_loss` of the
    /// run without control (with `max_seeds`: the 95 % interval of its mean
    /// decides against it).
    pub target_shipped: Option<f64>,
    /// Lots each seed's run must ship, by seed from the options' seed
    /// (empty: none): a limit ships enough when its runs' mean of lots
    /// shipped minus these is at least 0, a paired comparison with the
    /// runs the targets come from (with `max_seeds`: its 95 % interval
    /// decides against it). Before `target_shipped`; needs a target for
    /// every seed a limit may get.
    pub target_by_seed: Vec<f64>,
}

impl Default for Tuning {
    fn default() -> Self {
        Self {
            control: Control::Workload,
            max_loss: 0.01,
            tolerance: 0.05,
            seeds: 1,
            max_seeds: 0,
            target_shipped: None,
            target_by_seed: Vec::new(),
        }
    }
}

impl Tuning {
    /// Returns the value after `f` changed it (the type is `#[non_exhaustive]`).
    #[must_use]
    pub fn with(mut self, f: impl FnOnce(&mut Self)) -> Self {
        f(&mut self);
        self
    }
}

/// One seed's simulation in a [`Trial`].
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct Run {
    /// The scenario seed.
    pub seed: u64,
    /// Lots shipped.
    pub shipped: usize,
    /// Mean cycle time (release to ship), hours.
    pub cycle_time_h: Option<f64>,
    /// Mean lead time (planned release to ship), hours: the cycle time
    /// without release control.
    pub lead_time_h: Option<f64>,
    /// Lots in the line at the end.
    pub wip_end: i64,
}

/// One limit tried by [`tune_release`]: its runs (one per seed) and their means.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct Trial {
    /// The limit (lots or hours); `None`: no release control.
    pub limit: Option<f64>,
    /// Lots shipped (mean over the seeds, rounded).
    pub shipped: usize,
    /// Mean cycle time (release to ship), hours (mean over the seeds).
    pub cycle_time_h: Option<f64>,
    /// Mean lead time (planned release to ship), hours: the cycle time
    /// without release control (mean over the seeds).
    pub lead_time_h: Option<f64>,
    /// Lots in the line at the end (mean over the seeds, rounded).
    pub wip_end: i64,
    /// Whether it ships enough: its mean at least `1 - max_loss` of the
    /// mean without control.
    pub feasible: bool,
    /// The runs, by seed.
    pub runs: Vec<Run>,
}

/// Student's t for a two-sided 95 % interval with `df` degrees of freedom.
fn t95(df: usize) -> f64 {
    const T: [f64; 30] = [
        12.706, 4.303, 3.182, 2.776, 2.571, 2.447, 2.365, 2.306, 2.262, 2.228, 2.201, 2.179, 2.160, 2.145, 2.131,
        2.120, 2.110, 2.101, 2.093, 2.086, 2.080, 2.074, 2.069, 2.064, 2.060, 2.056, 2.052, 2.048, 2.045, 2.042,
    ];
    T.get(df.wrapping_sub(1)).copied().unwrap_or(1.96)
}

impl Trial {
    /// Half-width of the 95 % confidence interval of the mean of `figure`
    /// over the runs (Student's t); `None` with fewer than two values.
    pub fn ci95(&self, figure: impl Fn(&Run) -> Option<f64>) -> Option<f64> {
        ci95_of(&self.runs, figure)
    }
}

/// Half-width of the 95 % confidence interval of the mean of `figure` over `runs`.
fn ci95_of(runs: &[Run], figure: impl Fn(&Run) -> Option<f64>) -> Option<f64> {
    let xs: Vec<f64> = runs.iter().filter_map(figure).collect();
    let n = xs.len();
    if n < 2 {
        return None;
    }
    let mean = xs.iter().sum::<f64>() / n as f64;
    let var = xs.iter().map(|x| (x - mean) * (x - mean)).sum::<f64>() / (n - 1) as f64;
    Some(t95(n - 1) * (var / n as f64).sqrt())
}

/// Mean and 95 % half-width (Student's t; `None` with fewer than two
/// pairs) of `figure(b) - figure(a)` over the runs both have, by position
/// (seed); `None` without a pair.
pub fn paired_difference(a: &[Run], b: &[Run], figure: impl Fn(&Run) -> Option<f64>) -> Option<(f64, Option<f64>)> {
    let ds: Vec<f64> = a.iter().zip(b).filter_map(|(x, y)| Some(figure(y)? - figure(x)?)).collect();
    let n = ds.len();
    if n == 0 {
        return None;
    }
    let mean = ds.iter().sum::<f64>() / n as f64;
    let hw = (n >= 2).then(|| {
        let var = ds.iter().map(|d| (d - mean) * (d - mean)).sum::<f64>() / (n - 1) as f64;
        t95(n - 1) * (var / n as f64).sqrt()
    });
    Some((mean, hw))
}

/// Whether `d` is clear of `threshold` by more than the half-width `hw`
/// (an interval of width 0 is clear of anything it does not touch).
fn clear_of(d: f64, hw: Option<f64>, threshold: f64) -> bool {
    hw.is_some_and(|h| (d - threshold).abs() > h || (h == 0.0 && d != threshold))
}

/// Mean and 95 % half-width of lots shipped minus `by_seed` over `runs`
/// (by position: the seeds from the options' seed).
pub(crate) fn seed_gap(runs: &[Run], by_seed: &[f64]) -> (f64, Option<f64>) {
    let ds: Vec<f64> = runs.iter().zip(by_seed).map(|(r, t)| r.shipped as f64 - t).collect();
    let n = ds.len();
    let mean = ds.iter().sum::<f64>() / n as f64;
    let hw = (n >= 2).then(|| {
        let var = ds.iter().map(|d| (d - mean) * (d - mean)).sum::<f64>() / (n - 1) as f64;
        t95(n - 1) * (var / n as f64).sqrt()
    });
    (mean, hw)
}

/// Whether `by_seed` (if any) has a target for each of `most` seeds.
pub(crate) fn check_targets(by_seed: &[f64], most: u32) -> Result<(), BoxError> {
    if !by_seed.is_empty() && by_seed.len() < most as usize {
        return Err(format!("{} targets by seed for up to {most} seeds", by_seed.len()).into());
    }
    Ok(())
}

/// The mean of lots shipped over `runs`.
fn shipped_mean(runs: &[Run]) -> f64 {
    runs.iter().map(|r| r.shipped as f64).sum::<f64>() / runs.len() as f64
}

/// The runs of `scenarios` with `equipment`, in parallel chunks of
/// `threads`, each with the most lots in the line.
fn runs_of(
    s: &Setup,
    scenarios: &[Scenario],
    equipment: &BTreeMap<String, wafertwin_core::EquipmentType>,
    tool_group: &BTreeMap<String, String>,
    threads: usize,
) -> Result<Vec<(Run, i64)>, BoxError> {
    let mut done = Vec::new();
    for chunk in scenarios.chunks(threads) {
        let results: Vec<Result<(Run, i64), BoxError>> = std::thread::scope(|scope| {
            let handles: Vec<_> =
                chunk.iter().map(|sc| scope.spawn(|| run_once(s, sc, equipment, tool_group))).collect();
            handles.into_iter().map(|h| h.join().unwrap_or_else(|_| Err("a run panicked".into()))).collect()
        });
        for r in results {
            done.push(r?);
        }
    }
    Ok(done)
}

/// A trial of `limit` from its runs (by seed), with their means.
fn release_trial(limit: Option<f64>, runs: Vec<Run>, feasible: bool) -> Trial {
    let n = runs.len() as f64;
    Trial {
        limit,
        shipped: shipped_mean(&runs).round() as usize,
        cycle_time_h: mean_of(runs.iter().map(|r| r.cycle_time_h)),
        lead_time_h: mean_of(runs.iter().map(|r| r.lead_time_h)),
        wip_end: (runs.iter().map(|r| r.wip_end as f64).sum::<f64>() / n).round() as i64,
        feasible,
        runs,
    }
}

/// What [`tune_release`] found.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct Tuned {
    /// Every limit tried, the run without control first.
    pub trials: Vec<Trial>,
    /// The smallest limit found that ships enough (the shortest cycle time
    /// at the allowed loss); `None` if none did.
    pub tightest: Option<Trial>,
    /// Of the trials that ship enough, the one of the shortest lead time
    /// (possibly the run without control).
    pub best: Trial,
}

/// [`tune_release_with`] on one seed.
pub fn tune_release(
    spec: &Path,
    opts: &Options,
    control: Control,
    max_loss: f64,
    tolerance: f64,
    progress: &mut dyn FnMut(&Trial),
) -> Result<Tuned, BoxError> {
    let tuning = Tuning {
        control,
        max_loss,
        tolerance,
        seeds: 1,
        max_seeds: 0,
        target_shipped: None,
        target_by_seed: Vec::new(),
    };
    tune_release_with(spec, opts, &tuning, progress)
}

/// One run of the line: its KPIs and the most lots in it at once.
fn run_once(
    s: &Setup,
    scenario: &Scenario,
    equipment: &BTreeMap<String, wafertwin_core::EquipmentType>,
    tool_group: &BTreeMap<String, String>,
) -> Result<(Run, i64), BoxError> {
    run_input(s, s.input_with(scenario, equipment), tool_group)
}

/// One run of `input` (built from `s`, parts replaced): its KPIs and the most lots in it at once.
fn run_input(s: &Setup, input: SimInput<'_>, tool_group: &BTreeMap<String, String>) -> Result<(Run, i64), BoxError> {
    let seed = input.scenario.seed;
    let mut kpi = Kpi::new(Some(tool_group));
    let (mut failed, mut in_line, mut most) = (None, 0i64, 0i64);
    let run = wafertwin_sim::run_with(input, &s.registry, &mut |batch| {
        for e in batch.drain(..) {
            match e.kind {
                EventKind::LotRelease => in_line += 1,
                EventKind::LotShip | EventKind::LotScrap => in_line -= 1,
                _ => {}
            }
            most = most.max(in_line);
            if failed.is_none() {
                failed = kpi.push(&e).err();
            }
        }
    });
    run.map_err(|e| format!("simulation: {e}"))?;
    if let Some(e) = failed {
        return Err(format!("KPIs: {e}").into());
    }
    let k = step("KPIs", kpi.finish())?;
    let lead_time_h = k.release_hold.as_ref().map_or(k.mean_cycle_time_h, |h| h.mean_lead_time_h);
    let run = Run { seed, shipped: k.lots_shipped, cycle_time_h: k.mean_cycle_time_h, lead_time_h, wip_end: k.wip_end };
    Ok((run, most))
}

/// Mean of the values present.
fn mean_of(xs: impl Iterator<Item = Option<f64>>) -> Option<f64> {
    let xs: Vec<f64> = xs.flatten().collect();
    (!xs.is_empty()).then(|| xs.iter().sum::<f64>() / xs.len() as f64)
}

/// Threads for parallel simulations (tune, tune-pm, tune-joint, downtime,
/// improve, fit): the environment variable `WAFERTWIN_THREADS` when it is a
/// positive number, else the available parallelism. Each simulation holds
/// its own line state, so fewer threads need less memory on long horizons.
#[must_use]
pub fn threads() -> usize {
    std::env::var("WAFERTWIN_THREADS")
        .ok()
        .and_then(|v| v.trim().parse::<usize>().ok())
        .filter(|&n| n > 0)
        .unwrap_or_else(|| std::thread::available_parallelism().map_or(1, |n| n.get()))
}

/// Searches the release-control limit that cuts the cycle time most while
/// shipping at least `1 - max_loss` of the lots the line ships without
/// control, by simulation only (no sensors, no outputs).
///
/// Simulations run in parallel on [`threads`] threads.
///
/// It runs the line without control first, then brackets the limit
/// (CONWIP: from the most lots seen in the line, halving; workload: from
/// 24 h, doubling until it ships enough, then halving until it does not)
/// and bisects geometrically until the bracket is within `tolerance`
/// (relative; CONWIP stops at one lot). Throughput is taken as growing with
/// the limit; with one seed that holds only up to its noise, so `seeds`
/// runs each limit on several seeds (in parallel) and compares means, and
/// `max_seeds` adds seeds while a limit's paired difference is unclear.
/// `progress` sees each trial as it ends (the run without control may get
/// more seeds after its own line).
pub fn tune_release_with(
    spec: &Path,
    opts: &Options,
    tuning: &Tuning,
    progress: &mut dyn FnMut(&Trial),
) -> Result<Tuned, BoxError> {
    let s = setup(spec, &uncontrolled(opts))?;
    tune_on(&s, opts, tuning, progress)
}

/// The options without release control (what the searches start from).
fn uncontrolled(opts: &Options) -> Options {
    let mut base = opts.clone();
    base.conwip = None;
    base.bottleneck_h = None;
    base
}

/// [`tune_release_with`] on a line already set up (without release control).
fn tune_on(s: &Setup, opts: &Options, tuning: &Tuning, progress: &mut dyn FnMut(&Trial)) -> Result<Tuned, BoxError> {
    let Tuning { control, max_loss, tolerance, seeds, max_seeds, target_shipped, ref target_by_seed } = *tuning;
    let by_seed = !target_by_seed.is_empty();
    if !(0.0..1.0).contains(&max_loss) {
        return Err(format!("max loss {max_loss} not in [0, 1)").into());
    }
    if tolerance.is_nan() || tolerance <= 0.0 {
        return Err(format!("tolerance {tolerance} not positive").into());
    }
    if seeds == 0 {
        return Err("tuning needs at least one seed".into());
    }
    check_targets(target_by_seed, seeds.max(max_seeds))?;
    let tool_group: BTreeMap<String, String> =
        s.line.placements.iter().map(|p| (p.tool_id.clone(), p.tool_group.clone())).collect();
    let threads = crate::threads();
    let mut trials: Vec<Trial> = Vec::new();
    let mut target = 0.0;
    // the runs of `limit` on seeds `from` .. `from + n`
    let simulate_seeds = |limit: Option<f64>, from: u64, n: u32| -> Result<Vec<(Run, i64)>, BoxError> {
        let mut control_at = ReleaseControl::default();
        match (control, limit) {
            (_, None) => {}
            (Control::Conwip, Some(l)) => control_at.wip_lots = Some(l as u32),
            (Control::Workload, Some(l)) => {
                control_at.bottleneck_h = Some(l);
                control_at.bottleneck.clone_from(&opts.bottleneck);
            }
        }
        let scenarios: Vec<Scenario> = (0..u64::from(n))
            .map(|k| {
                let mut sc = s.scenario.clone();
                sc.seed = from + k;
                sc.release_control = limit.map(|_| control_at.clone());
                sc
            })
            .collect();
        runs_of(s, &scenarios, &s.fab.equipment, &tool_group, threads)
    };
    let trial_of = release_trial;
    let mut simulate = |limit: Option<f64>, trials: &mut Vec<Trial>| -> Result<(bool, i64), BoxError> {
        if let Some(t) = trials.iter().find(|t| limit.is_some() && t.limit == limit) {
            return Ok((t.feasible, 0));
        }
        let done = simulate_seeds(limit, opts.seed, seeds)?;
        let most = done.iter().map(|d| d.1).max().unwrap_or(0);
        let mut runs: Vec<Run> = done.into_iter().map(|d| d.0).collect();
        let shipped = shipped_mean(&runs);
        if limit.is_none() {
            target = target_shipped.unwrap_or((1.0 - max_loss) * shipped);
        }
        let mut feasible = if by_seed { seed_gap(&runs, target_by_seed).0 >= 0.0 } else { shipped >= target };
        if limit.is_some() && max_seeds > seeds {
            loop {
                let n = runs.len();
                let (d, hw, threshold) = match target_shipped {
                    _ if by_seed => {
                        let (d, hw) = seed_gap(&runs, target_by_seed);
                        (d, hw, 0.0)
                    }
                    Some(t) => (shipped_mean(&runs), ci95_of(&runs, |r| Some(r.shipped as f64)), t),
                    None => {
                        let base = &trials[0].runs[..n];
                        let (d, hw) =
                            paired_difference(base, &runs, |r| Some(r.shipped as f64)).expect("runs on the same seeds");
                        (d, hw, -max_loss * shipped_mean(base))
                    }
                };
                feasible = d >= threshold;
                if clear_of(d, hw, threshold) || n >= max_seeds as usize {
                    break;
                }
                let more = seeds.min(max_seeds - n as u32);
                runs.extend(simulate_seeds(limit, opts.seed + n as u64, more)?.into_iter().map(|d| d.0));
                let have = trials[0].runs.len();
                if target_shipped.is_none() && !by_seed && have < runs.len() {
                    let added = simulate_seeds(None, opts.seed + have as u64, (runs.len() - have) as u32)?;
                    let mut base = std::mem::take(&mut trials[0].runs);
                    base.extend(added.into_iter().map(|d| d.0));
                    trials[0] = trial_of(None, base, true);
                }
            }
        }
        let trial = trial_of(limit, runs, feasible);
        progress(&trial);
        let ok = trial.feasible;
        trials.push(trial);
        Ok((ok, most))
    };
    let (_, most) = simulate(None, &mut trials)?;
    // hi ships enough, lo does not (or is the least limit there is)
    let least = match control {
        Control::Conwip => 1.0,
        Control::Workload => 0.25,
    };
    let (mut lo, mut hi) = match control {
        Control::Conwip => (None, Some(most.max(1) as f64)),
        Control::Workload => {
            let mut h = 24.0;
            loop {
                if simulate(Some(h), &mut trials)?.0 {
                    // the last doubling's start ships too few
                    break ((h > 24.0).then_some(h / 2.0), Some(h));
                }
                if h > 1e6 {
                    break (Some(h), None);
                }
                h *= 2.0;
            }
        }
    };
    if let Some(h) = hi {
        let mut l = h;
        while lo.is_none() && l > least {
            l = match control {
                Control::Conwip => (l / 2.0).floor().max(least),
                Control::Workload => (l / 2.0).max(least),
            };
            if simulate(Some(l), &mut trials)?.0 {
                hi = Some(l);
            } else {
                lo = Some(l);
            }
        }
    }
    if let (Some(mut l), Some(mut h)) = (lo, hi) {
        loop {
            let m = match control {
                Control::Conwip if h - l <= 1.0 => break,
                Control::Conwip => ((l * h).sqrt().round()).clamp(l + 1.0, h - 1.0),
                Control::Workload if h / l <= 1.0 + tolerance => break,
                Control::Workload => (l * h).sqrt(),
            };
            if simulate(Some(m), &mut trials)?.0 {
                h = m;
            } else {
                l = m;
            }
        }
        hi = Some(h);
    }
    // CONWIP's first bound is never simulated when the halving finds no tighter one
    if let Some(h) = hi
        && !trials.iter().any(|t| t.limit == Some(h))
    {
        simulate(Some(h), &mut trials)?;
    }
    let tightest = hi.and_then(|h| trials.iter().find(|t| t.limit == Some(h)).cloned());
    let best = trials
        .iter()
        .filter(|t| t.feasible)
        .min_by(|a, b| a.lead_time_h.unwrap_or(f64::INFINITY).total_cmp(&b.lead_time_h.unwrap_or(f64::INFINITY)))
        .unwrap_or(&trials[0])
        .clone();
    Ok(Tuned { trials, tightest, best })
}
