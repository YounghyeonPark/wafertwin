//! `wafertwin._engine`: the Rust crates for Python (ADR 0004, 0005).
//!
//! A low-level module next to the frozen Python reference (stage 8a). The
//! public `wafertwin.*` functions call it through `wafertwin.core.engine`, keeping
//! their signatures and pydantic models (stage 8b).
//!
//! The boundary is JSON text: objects as `model_dump_json(exclude_none=True)`
//! writes them, lists of objects as JSON arrays, events as JSONL (one
//! `SimEvent` per line, or one JSON array). Lists of equipment, routes and recipes keep the
//! order of the Python dicts. Every input is validated like
//! `wafertwin_core::from_json` (unknown fields are errors); errors raise
//! `ValueError`.
//!
//! Python dispatchers (`simulate(dispatchers={rule: obj})`) run inside the
//! simulator: [`PyDispatcher`] takes the GIL back for each decision and
//! calls `obj.pick(queue, now)` with a list of [`QueueEntry`]. An exception
//! (or an index out of range) stops the run and is raised as `RuntimeError`
//! with it as the cause.
//!
//! Large runs keep their events in Rust: [`Events`] (Python
//! `wafertwin.core.EventLog`) is accepted wherever events are, without the
//! JSON round trip.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Arc, Mutex};

use pyo3::exceptions::{PyRuntimeError, PyValueError};
use pyo3::prelude::*;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use wafertwin_core::plugins::{
    AlarmContext, Dispatcher, ExportContext, MaintenanceAction, MaintenancePolicy, QueueEntry as Entry, SolveContext,
};
use wafertwin_core::{
    AmhsGraph, EquipmentType, Layout, ProductSpec, Recipe, Registry, Route, Scenario, SimEvent, SiteSpec, Step,
    ToolGroup, ToolSetting, Validate, from_json, from_value,
};

fn err(what: &str, e: impl std::fmt::Display) -> PyErr {
    PyValueError::new_err(format!("{what}: {e}"))
}

fn one<T: DeserializeOwned + Validate>(what: &str, text: &str) -> PyResult<T> {
    from_json(text).map_err(|e| err(what, e))
}

fn list<T: DeserializeOwned + Validate>(what: &str, text: &str) -> PyResult<Vec<T>> {
    // fast path straight into the types; on a parse error go through values for the item's index
    if let Ok(items) = serde_json::from_str::<Vec<T>>(text) {
        for (i, item) in items.iter().enumerate() {
            item.validate().map_err(|e| err(&format!("{what}[{i}]"), e))?;
        }
        return Ok(items);
    }
    let items: Vec<Value> = serde_json::from_str(text).map_err(|e| err(what, e))?;
    items.into_iter().enumerate().map(|(i, v)| from_value(v).map_err(|e| err(&format!("{what}[{i}]"), e))).collect()
}

fn equipment(text: &str) -> PyResult<BTreeMap<String, EquipmentType>> {
    Ok(list::<EquipmentType>("equipment", text)?.into_iter().map(|e| (e.id.clone(), e)).collect())
}

fn routes(text: &str) -> PyResult<BTreeMap<String, Route>> {
    Ok(list::<Route>("routes", text)?.into_iter().map(|r| (r.id.clone(), r)).collect())
}

/// Events as JSONL, or as one JSON array (what pydantic's bulk `dump_json`
/// writes), their texts shared ([`wafertwin_core::Interner`]).
fn events(text: &str) -> PyResult<Vec<SimEvent>> {
    let mut events: Vec<SimEvent> = if text.trim_start().starts_with('[') {
        list("events", text)?
    } else {
        text.lines()
            .enumerate()
            .filter(|(_, l)| !l.trim().is_empty())
            .map(|(i, l)| from_json(l).map_err(|e| err(&format!("events line {}", i + 1), e)))
            .collect::<PyResult<_>>()?
    };
    let mut names = wafertwin_core::Interner::default();
    events.iter_mut().for_each(|e| names.intern(e));
    Ok(events)
}

/// Events held in Rust, shared without copies.
#[pyclass(module = "wafertwin._engine", frozen)]
struct Events(Arc<Vec<SimEvent>>);

#[pymethods]
impl Events {
    /// From JSONL or a JSON array (empty by default).
    #[new]
    #[pyo3(signature = (text=""))]
    fn new(text: &str) -> PyResult<Self> {
        Ok(Self(Arc::new(events(text)?)))
    }

    /// Reads an `events.parquet` file.
    #[staticmethod]
    fn from_parquet(py: Python<'_>, path: &str) -> PyResult<Self> {
        let events = py.detach(|| wafertwin_parquet::read_events(Path::new(path))).map_err(|e| err("parquet", e))?;
        Ok(Self(Arc::new(events)))
    }

    fn __len__(&self) -> usize {
        self.0.len()
    }

    /// Events `start..stop` (clamped) as JSONL.
    #[pyo3(signature = (start=0, stop=None))]
    fn jsonl(&self, start: usize, stop: Option<usize>) -> String {
        let stop = stop.unwrap_or(self.0.len()).min(self.0.len());
        jsonl(&self.0[start.min(stop)..stop])
    }

    /// Number of events per kind.
    fn kinds(&self) -> BTreeMap<String, usize> {
        let mut m = BTreeMap::new();
        for e in self.0.iter() {
            *m.entry(e.kind.to_string()).or_default() += 1;
        }
        m
    }

    /// Writes `events.jsonl` text; returns the number of events.
    fn to_jsonl(&self, py: Python<'_>, path: &str) -> PyResult<usize> {
        let events = Arc::clone(&self.0);
        py.detach(move || wafertwin_core::write_jsonl(events.iter(), Path::new(path))).map_err(|e| err("events", e))
    }

    /// Writes a Parquet file; returns the number of events.
    fn to_parquet(&self, py: Python<'_>, path: &str) -> PyResult<usize> {
        let events = Arc::clone(&self.0);
        py.detach(move || wafertwin_parquet::write_events(Path::new(path), events.iter()))
            .map_err(|e| err("parquet", e))
    }

    /// These events (in time order) with `alarms` (JSONL) merged in after
    /// events of the same time, as a stable sort would place them.
    fn with_alarms(&self, alarms: &str) -> PyResult<Self> {
        let alarms = events(alarms)?;
        Ok(Self(Arc::new(wafertwin_cli::merge_alarms(self.0.as_ref().clone(), alarms))))
    }

    /// The events up to `end_min` (inclusive), for a scene of the first hours.
    fn until(&self, end_min: f64) -> Self {
        Self(Arc::new(wafertwin_cli::scene_events(&self.0, Some(end_min / 60.0)).to_vec()))
    }
}

/// Events from an [`Events`] handle or from JSON text.
fn events_of(obj: &Bound<'_, PyAny>) -> PyResult<Arc<Vec<SimEvent>>> {
    if let Ok(h) = obj.cast::<Events>() {
        return Ok(Arc::clone(&h.get().0));
    }
    let text: &str = obj.extract().map_err(|_| err("events", "expected JSONL text or an Events handle"))?;
    Ok(Arc::new(events(text)?))
}

fn jsonl(events: &[SimEvent]) -> String {
    events.iter().map(|e| serde_json::to_string(e).expect("events serialize") + "\n").collect()
}

fn to_json<T: serde::Serialize>(v: &T) -> String {
    serde_json::to_string(v).expect("canonical objects serialize")
}

fn registry() -> Registry {
    let mut r = Registry::new();
    wafertwin_ingest::register(&mut r);
    wafertwin_layout::register(&mut r);
    wafertwin_sim::register(&mut r);
    wafertwin_viewer::register(&mut r);
    r
}

/// Reads a fab spec (or an SMT2020 workbook). Returns JSON with `products`,
/// `site`, `routes`, `equipment`, `recipes`, `tool_settings`, `tool_groups`
/// (lists in the spec's order) and the reader's `notes`.
#[pyfunction]
#[pyo3(signature = (path, plugin=None))]
fn load(path: &str, plugin: Option<&str>) -> PyResult<String> {
    let raw = wafertwin_ingest::read_raw(Path::new(path), plugin, &registry()).map_err(|e| err("ingest", e))?;
    let fab = wafertwin_ingest::FabInputs::from_raw(&raw).map_err(|e| err("ingest", e))?;
    // recipes and equipment are keyed by id in Rust; give them back in the spec's order
    let order = |section: &str| -> Vec<String> {
        raw[section].as_array().map_or_else(Vec::new, |a| {
            let mut seen = Vec::new();
            for id in a.iter().filter_map(|x| x["id"].as_str()) {
                if !seen.iter().any(|s| s == id) {
                    seen.push(id.to_string());
                }
            }
            seen
        })
    };
    let in_order = |section: &str, by_id: &dyn Fn(&str) -> Option<Value>| -> Vec<Value> {
        order(section).iter().filter_map(|id| by_id(id)).collect()
    };
    let out = json!({
        "products": fab.products,
        "site": fab.site,
        "routes": fab.routes_in_order().collect::<Vec<_>>(),
        "equipment": in_order("equipment", &|id| fab.equipment.get(id).map(|e| serde_json::to_value(e).unwrap())),
        "recipes": in_order("recipes", &|id| fab.recipes.get(id).map(|r| serde_json::to_value(r).unwrap())),
        "tool_settings": fab.tool_settings,
        "tool_groups": fab.tool_groups,
        "notes": raw.get("notes").cloned().unwrap_or_else(|| json!([])),
    });
    Ok(out.to_string())
}

/// Converts an SMT2020 workbook: the `fabspec-json` document with
/// `tool_groups`, plus `notes` on what is not modelled.
#[pyfunction]
fn read_smt2020(path: &str) -> PyResult<String> {
    let mut import = wafertwin_ingest::smt2020::read(Path::new(path)).map_err(|e| err("smt2020", e))?;
    import.spec["notes"] = json!(import.notes);
    Ok(import.spec.to_string())
}

/// A synthetic fab spec (`fabspec-json` document) of any size.
#[pyfunction]
#[pyo3(signature = (tool_types=30, layers=20, products=3, wafer_starts_per_month=40_000.0, lot_size=25, seed=0, target_utilization=0.85, rows=1))]
#[allow(clippy::too_many_arguments)]
fn synthetic_fab(
    tool_types: usize,
    layers: u32,
    products: u32,
    wafer_starts_per_month: f64,
    lot_size: u32,
    seed: u64,
    target_utilization: f64,
    rows: u32,
) -> PyResult<String> {
    let p = {
        let mut v = wafertwin_ingest::synthetic::Params::default();
        v.rows = rows;
        v.tool_types = tool_types;
        v.layers = layers;
        v.products = products;
        v.wafer_starts_per_month = wafer_starts_per_month;
        v.lot_size = lot_size;
        v.seed = seed;
        v.target_utilization = target_utilization;
        v
    };
    Ok(wafertwin_ingest::synthetic::generate(&p).map_err(|e| err("synthetic", e))?.to_string())
}

/// Static capacity plan: tool groups (JSON array) for the planned utilization.
#[pyfunction]
#[pyo3(signature = (products, routes_, equipment_, target_utilization=0.85))]
fn plan(products: &str, routes_: &str, equipment_: &str, target_utilization: f64) -> PyResult<String> {
    let products: Vec<ProductSpec> = list("products", products)?;
    let groups = wafertwin_capacity::plan(&products, &routes(routes_)?, &equipment(equipment_)?, target_utilization)
        .map_err(|e| err("capacity", e))?;
    Ok(to_json(&groups))
}

/// Steps whose `process_time_min` differs from their timed recipe's full-batch time (JSON array of strings).
#[pyfunction]
fn recipe_time_issues(products: &str, routes_: &str, recipes_: &str) -> PyResult<String> {
    let products: Vec<ProductSpec> = list("products", products)?;
    let recipes: BTreeMap<String, Recipe> =
        list::<Recipe>("recipes", recipes_)?.into_iter().map(|r| (r.id.clone(), r)).collect();
    Ok(to_json(&wafertwin_capacity::recipe_time_issues(&products, &routes(routes_)?, &recipes)))
}

/// Lays out tool groups with a registered solver (`bay-grid`, `bay-rows`,
/// `bay-spine`); `config`: the solver's settings as JSON (`{"rows": R}`, R a
/// number, `"fewest"` or `"best"`).
/// `flows`: JSON list of `[from_group, to_group, lots_a_month]`. Returns the layout as JSON.
#[pyfunction]
#[pyo3(signature = (tool_groups, site, equipment_="[]", solver="bay-grid", flows="[]", config="null"))]
fn generate_layout(
    tool_groups: &str,
    site: &str,
    equipment_: &str,
    solver: &str,
    flows: &str,
    config: &str,
) -> PyResult<String> {
    let groups: Vec<ToolGroup> = list("tool_groups", tool_groups)?;
    let site: SiteSpec = one("site", site)?;
    let eq = equipment(equipment_)?;
    let flows: Vec<(String, String, f64)> = serde_json::from_str(flows).map_err(|e| err("flows", e))?;
    let ctx = {
        let mut v = SolveContext::default();
        v.equipment = &eq;
        v.flows = &flows;
        v
    };
    let config: serde_json::Value = serde_json::from_str(config).map_err(|e| err("config", e))?;
    let layout = wafertwin_layout::generate_with(&groups, &site, solver, &config, &registry(), &ctx)
        .map_err(|e| err("layout", e))?;
    Ok(to_json(&layout))
}

/// Lot moves a month between tool groups: JSON list of `[from, to, lots]`.
#[pyfunction]
fn group_flows(products: &str, routes_: &str) -> PyResult<String> {
    let products: Vec<ProductSpec> = list("products", products)?;
    let flows = wafertwin_capacity::group_flows(&products, &routes(routes_)?).map_err(|e| err("capacity", e))?;
    Ok(to_json(&flows))
}

/// Lot-metres a month of `flows` on the layout's loop.
#[pyfunction]
fn flow_distance_m(layout: &str, flows: &str) -> PyResult<f64> {
    let layout: Layout = one("layout", layout)?;
    let flows: Vec<(String, String, f64)> = serde_json::from_str(flows).map_err(|e| err("flows", e))?;
    Ok(wafertwin_layout::flow_distance_m(&layout, &flows))
}

/// The interbay OHT loop of a layout, as JSON.
#[pyfunction]
#[pyo3(signature = (layout, speed_m_s=3.0, vehicles=10))]
fn build_loop(layout: &str, speed_m_s: f64, vehicles: u32) -> PyResult<String> {
    let layout: Layout = one("layout", layout)?;
    Ok(to_json(&wafertwin_amhs::build_loop(&layout, speed_m_s, vehicles)))
}

/// The network with a buffer stocker `{prefix}-{k}` in the middle of each lane, as JSON.
#[pyfunction]
fn add_lane_stockers(graph: &str, prefix: &str) -> PyResult<String> {
    let graph: AmhsGraph = one("amhs", graph)?;
    Ok(to_json(&wafertwin_amhs::add_lane_stockers(&graph, prefix).map_err(|e| err("amhs", e))?))
}

/// The loop with a stocker `name` at `x_m` on its front leg, as JSON.
#[pyfunction]
fn add_stocker(graph: &str, name: &str, x_m: f64) -> PyResult<String> {
    let graph: AmhsGraph = one("amhs", graph)?;
    Ok(to_json(&wafertwin_amhs::add_stocker(&graph, name, x_m).map_err(|e| err("amhs", e))?))
}

/// The network with an intrabay rail and tool load ports in each bay:
/// `{"graph": ..., "issues": [...]}` as JSON.
#[pyfunction]
#[pyo3(signature = (graph, layout, tool_groups, equipment_="[]"))]
fn add_intrabay(graph: &str, layout: &str, tool_groups: &str, equipment_: &str) -> PyResult<String> {
    let graph: AmhsGraph = one("amhs", graph)?;
    let layout: Layout = one("layout", layout)?;
    let groups: Vec<ToolGroup> = list("tool_groups", tool_groups)?;
    let eq = equipment(equipment_)?;
    Ok(to_json(&wafertwin_amhs::add_intrabay(&graph, &layout, &groups, &eq)))
}

/// A network from drawn rails and ports: `{"graph": ..., "issues": [...]}` as JSON.
#[pyfunction]
#[pyo3(signature = (rails, ports, id="amhs", speed_m_s=3.0, vehicles=10))]
fn rail_graph(rails: &str, ports: &str, id: &str, speed_m_s: f64, vehicles: u32) -> PyResult<String> {
    let rails: Vec<wafertwin_amhs::Rail> = list("rails", rails)?;
    let ports: Vec<wafertwin_amhs::RailPort> = list("ports", ports)?;
    Ok(to_json(&wafertwin_amhs::rail_graph(id, &rails, &ports, speed_m_s, vehicles)))
}

/// Shortest rail distance in metres between two nodes (`inf` if unreachable).
#[pyfunction]
fn shortest_path_m(graph: &str, src: &str, dst: &str) -> PyResult<f64> {
    let graph: AmhsGraph = one("amhs", graph)?;
    Ok(wafertwin_amhs::shortest_path_m(&graph, src, dst))
}

/// Minutes to move a lot from one bay's port to another's, handling included.
#[pyfunction]
#[pyo3(signature = (graph, src_bay, dst_bay, handling_min=1.0))]
fn travel_time_min(graph: &str, src_bay: &str, dst_bay: &str, handling_min: f64) -> PyResult<f64> {
    let graph: AmhsGraph = one("amhs", graph)?;
    Ok(wafertwin_amhs::travel_time_min(&graph, src_bay, dst_bay, handling_min))
}

/// An equipment type's sensors: its template's, overridden or extended by its own (JSON array).
#[pyfunction]
fn sensors_for(equipment_type: &str) -> PyResult<String> {
    let eq: EquipmentType = one("equipment", equipment_type)?;
    Ok(to_json(&wafertwin_sensors::sensors_for(Some(&eq)).map_err(|e| err("sensors", e))?))
}

/// The built-in sensor templates as a JSON object `{name: [sensor, ...]}`.
#[pyfunction]
fn templates() -> String {
    let all: BTreeMap<&str, Vec<wafertwin_core::SensorSpec>> = wafertwin_sensors::templates::NAMES
        .iter()
        .map(|&n| (n, wafertwin_sensors::templates::template(n).expect("listed template exists")))
        .collect();
    to_json(&all)
}

/// A lot waiting in a tool group's queue, as a Python dispatcher sees it
/// (`wafertwin_core::plugins::QueueEntry`). Times in minutes since the
/// scenario's start. `entry[0]`, `entry[1]` (and unpacking) give
/// `(lot_id, arrival_t)`, the queue items of the original protocol.
#[pyclass(module = "wafertwin._engine", frozen, get_all)]
struct QueueEntry {
    lot_id: String,
    arrival_t: f64,
    release_t: f64,
    due_t: f64,
    step_process_min: f64,
    remaining_process_min: f64,
    priority: u32,
    setup_min: f64,
    queue_deadline_t: f64,
    next_work_min: f64,
    setup: Option<String>,
}

#[pymethods]
impl QueueEntry {
    fn __len__(&self) -> usize {
        2
    }

    fn __getitem__(&self, py: Python<'_>, i: isize) -> PyResult<Py<PyAny>> {
        match i {
            0 | -2 => Ok(self.lot_id.clone().into_pyobject(py)?.into_any().unbind()),
            1 | -1 => Ok(self.arrival_t.into_pyobject(py)?.into_any().unbind()),
            _ => Err(pyo3::exceptions::PyIndexError::new_err("QueueEntry index out of range")),
        }
    }

    fn __repr__(&self) -> String {
        format!("QueueEntry(lot_id={:?}, arrival_t={})", self.lot_id, self.arrival_t)
    }
}

impl From<&Entry> for QueueEntry {
    fn from(e: &Entry) -> Self {
        Self {
            lot_id: e.lot_id.clone(),
            arrival_t: e.arrival_t,
            release_t: e.release_t,
            due_t: e.due_t,
            step_process_min: e.step_process_min,
            remaining_process_min: e.remaining_process_min,
            priority: e.priority,
            setup_min: e.setup_min,
            queue_deadline_t: e.queue_deadline_t,
            next_work_min: e.next_work_min,
            setup: e.setup.clone(),
        }
    }
}

/// A Python plugin, shared by its users (the groups of a dispatch rule);
/// keeps the first error it raised.
struct PyPlugin {
    obj: Py<PyAny>,
    needs_next_work: bool,
    error: Mutex<Option<PyErr>>,
}

impl PyPlugin {
    fn new(obj: Py<PyAny>, needs_next_work: bool) -> Arc<Self> {
        Arc::new(Self { obj, needs_next_work, error: Mutex::new(None) })
    }

    /// Runs `call` unless the plugin has failed; on an error keeps it and
    /// returns `fallback`.
    fn guard<T>(&self, fallback: T, call: impl FnOnce(Python<'_>) -> PyResult<T>) -> T {
        let mut error = self.error.lock().expect("not poisoned");
        if error.is_some() {
            return fallback;
        }
        Python::attach(|py| match call(py) {
            Ok(v) => v,
            Err(e) => {
                *error = Some(e);
                fallback
            }
        })
    }

    fn failed(&self) -> bool {
        self.error.lock().expect("not poisoned").is_some()
    }
}

struct PyDispatcher(Arc<PyPlugin>);

impl PyDispatcher {
    fn try_pick(&self, py: Python<'_>, queue: &[Entry], now: f64) -> PyResult<usize> {
        let items = queue.iter().map(|e| Py::new(py, QueueEntry::from(e))).collect::<PyResult<Vec<_>>>()?;
        let i: usize = self.0.obj.call_method1(py, "pick", (items, now))?.extract(py)?;
        if i >= queue.len() {
            return Err(pyo3::exceptions::PyIndexError::new_err(format!(
                "pick returned {i} for a queue of {}",
                queue.len()
            )));
        }
        Ok(i)
    }
}

impl Dispatcher for PyDispatcher {
    fn pick(&self, queue: &[Entry], now: f64) -> usize {
        self.0.guard(0, |py| self.try_pick(py, queue, now))
    }

    fn needs_next_work(&self) -> bool {
        self.0.needs_next_work
    }

    fn failed(&self) -> bool {
        self.0.failed()
    }
}

/// A Python maintenance policy: `on_alarm(alarm)` with a dict (`tool_id`,
/// `tool_group`, `state`, `queue_lots`, `now`, `tools`, `tools_up`,
/// `pm_in_min`, `lead_h`, `alarm_age_min`) returning `"ignore"`,
/// `"after_job"`, `"now"`, `"with_pm"` or `("defer", minutes)`.
struct PyPolicy(Arc<PyPlugin>);

impl MaintenancePolicy for PyPolicy {
    fn on_alarm(&self, alarm: &AlarmContext<'_>) -> MaintenanceAction {
        self.0.guard(MaintenanceAction::Ignore, |py| {
            let ctx = pyo3::types::PyDict::new(py);
            ctx.set_item("tool_id", alarm.tool_id)?;
            ctx.set_item("tool_group", alarm.tool_group)?;
            ctx.set_item("state", alarm.state)?;
            ctx.set_item("queue_lots", alarm.queue_lots)?;
            ctx.set_item("now", alarm.now)?;
            ctx.set_item("tools", alarm.tools)?;
            ctx.set_item("tools_up", alarm.tools_up)?;
            ctx.set_item("pm_in_min", alarm.pm_in_min)?;
            ctx.set_item("lead_h", alarm.lead_h)?;
            ctx.set_item("alarm_age_min", alarm.alarm_age_min)?;
            let answer = self.0.obj.call_method1(py, "on_alarm", (ctx,))?;
            if let Ok((word, min)) = answer.extract::<(String, f64)>(py)
                && word == "defer"
            {
                return Ok(MaintenanceAction::Defer(min));
            }
            let word: Option<String> = answer.extract(py).ok();
            match word.as_deref() {
                Some("ignore") => Ok(MaintenanceAction::Ignore),
                Some("after_job") => Ok(MaintenanceAction::AfterJob),
                Some("now") => Ok(MaintenanceAction::Now),
                Some("with_pm") => Ok(MaintenanceAction::WithPm),
                _ => Err(PyValueError::new_err(format!(
                    "on_alarm returned {}; expected 'ignore', 'after_job', 'now', 'with_pm' or ('defer', minutes)",
                    answer.bind(py).repr()?
                ))),
            }
        })
    }

    fn failed(&self) -> bool {
        self.0.failed()
    }
}

/// The registry with the Python `dispatchers` (rule name -> object with
/// `pick`) and maintenance `policy` (registered under `policy_name`) added,
/// and their shared state.
fn with_plugins(
    py: Python<'_>,
    dispatchers: Option<BTreeMap<String, Py<PyAny>>>,
    policy: Option<(String, Py<PyAny>)>,
) -> PyResult<(Registry, Vec<Arc<PyPlugin>>)> {
    let mut registry = registry();
    let mut plugins = Vec::new();
    for (name, obj) in dispatchers.unwrap_or_default() {
        let needs_next_work = match obj.getattr(py, "needs_next_work") {
            Ok(v) => v.is_truthy(py)?,
            Err(_) => false,
        };
        let rule = PyPlugin::new(obj, needs_next_work);
        let shared = rule.clone();
        registry.dispatchers.register(name, move |_| Ok(Box::new(PyDispatcher(shared.clone()))));
        plugins.push(rule);
    }
    if let Some((name, obj)) = policy {
        let plugin = PyPlugin::new(obj, false);
        let shared = plugin.clone();
        registry.maintenance_policies.register(name, move |_| Ok(Box::new(PyPolicy(shared.clone()))));
        plugins.push(plugin);
    }
    Ok((registry, plugins))
}

#[allow(clippy::too_many_arguments)]
fn sim_events(
    py: Python<'_>,
    products: &str,
    routes_: &str,
    tool_groups: &str,
    layout: &str,
    scenario: &str,
    amhs: Option<&str>,
    equipment_: &str,
    recipes_: &str,
    dispatchers: Option<BTreeMap<String, Py<PyAny>>>,
    policy: Option<Py<PyAny>>,
) -> PyResult<Vec<SimEvent>> {
    let products: Vec<ProductSpec> = list("products", products)?;
    let routes = routes(routes_)?;
    let groups: Vec<ToolGroup> = list("tool_groups", tool_groups)?;
    let layout: Layout = one("layout", layout)?;
    let scenario: Scenario = one("scenario", scenario)?;
    let amhs: Option<AmhsGraph> = amhs.map(|a| one("amhs", a)).transpose()?;
    let eq = equipment(equipment_)?;
    let recipes: BTreeMap<String, Recipe> =
        list::<Recipe>("recipes", recipes_)?.into_iter().map(|r| (r.id.clone(), r)).collect();
    let policy = match (policy, &scenario.maintenance_policy) {
        (Some(obj), Some(name)) => Some((name.clone(), obj)),
        (Some(_), None) => return Err(PyValueError::new_err("policy: the scenario names no maintenance_policy")),
        (None, _) => None,
    };
    let (registry, plugins) = with_plugins(py, dispatchers, policy)?;
    let input = {
        let mut v = wafertwin_sim::SimInput::new(&products, &routes, &groups, &layout, &scenario, &eq);
        v.amhs = amhs.as_ref();
        v.recipes = &recipes;
        v
    };
    let result = py.detach(|| wafertwin_sim::run(input, &registry));
    if let Err(e @ (wafertwin_sim::SimError::DispatcherFailed { .. } | wafertwin_sim::SimError::PolicyFailed { .. })) =
        &result
    {
        let cause = plugins.iter().find_map(|r| r.error.lock().expect("not poisoned").take());
        let failed = PyRuntimeError::new_err(e.to_string());
        failed.set_cause(py, cause);
        return Err(failed);
    }
    result.map_err(|e| match e {
        // not a bad input: the run itself got stuck
        wafertwin_sim::SimError::RailDeadlock { .. } | wafertwin_sim::SimError::PortDeadlock { .. } => {
            PyRuntimeError::new_err(e.to_string())
        }
        e => err("simulation", e),
    })
}

/// Runs the discrete-event simulation. Returns the events as JSONL.
#[pyfunction]
#[pyo3(signature = (products, routes_, tool_groups, layout, scenario, amhs=None, equipment_="[]", recipes_="[]",
                    dispatchers=None, policy=None))]
#[allow(clippy::too_many_arguments)]
fn simulate(
    py: Python<'_>,
    products: &str,
    routes_: &str,
    tool_groups: &str,
    layout: &str,
    scenario: &str,
    amhs: Option<&str>,
    equipment_: &str,
    recipes_: &str,
    dispatchers: Option<BTreeMap<String, Py<PyAny>>>,
    policy: Option<Py<PyAny>>,
) -> PyResult<String> {
    let events = sim_events(
        py,
        products,
        routes_,
        tool_groups,
        layout,
        scenario,
        amhs,
        equipment_,
        recipes_,
        dispatchers,
        policy,
    )?;
    Ok(jsonl(&events))
}

/// Like [`simulate`], keeping the events in Rust.
#[pyfunction]
#[pyo3(signature = (products, routes_, tool_groups, layout, scenario, amhs=None, equipment_="[]", recipes_="[]",
                    dispatchers=None, policy=None))]
#[allow(clippy::too_many_arguments)]
fn simulate_events(
    py: Python<'_>,
    products: &str,
    routes_: &str,
    tool_groups: &str,
    layout: &str,
    scenario: &str,
    amhs: Option<&str>,
    equipment_: &str,
    recipes_: &str,
    dispatchers: Option<BTreeMap<String, Py<PyAny>>>,
    policy: Option<Py<PyAny>>,
) -> PyResult<Events> {
    let events = sim_events(
        py,
        products,
        routes_,
        tool_groups,
        layout,
        scenario,
        amhs,
        equipment_,
        recipes_,
        dispatchers,
        policy,
    )?;
    Ok(Events(Arc::new(events)))
}

/// `{tool_id: equipment type}` as JSON object of objects.
fn tools(text: &str) -> PyResult<BTreeMap<String, EquipmentType>> {
    let m: BTreeMap<String, Value> = serde_json::from_str(text).map_err(|e| err("tools", e))?;
    m.into_iter().map(|(k, v)| Ok((k.clone(), from_value(v).map_err(|e| err(&format!("tools[{k}]"), e))?))).collect()
}

fn context(steps: &str, recipes: &str, settings: &str) -> PyResult<wafertwin_sensors::Context> {
    let steps: BTreeMap<String, Step> = list::<Step>("steps", steps)?.into_iter().map(|s| (s.id.clone(), s)).collect();
    let recipes: BTreeMap<String, Recipe> =
        list::<Recipe>("recipes", recipes)?.into_iter().map(|r| (r.id.clone(), r)).collect();
    Ok(wafertwin_sensors::Context { steps, recipes, settings: list::<ToolSetting>("settings", settings)? })
}

/// Writes sensor readings as long-format CSV. `tools` maps tool id to its
/// equipment type (JSON object). Returns (rows written, alarm events as JSONL).
#[pyfunction]
#[pyo3(signature = (events_, tools_, path, period_min=5.0, seed=0, steps="[]", recipes="[]", settings="[]",
                    start_min=0.0, end_min=None))]
#[allow(clippy::too_many_arguments)]
fn write_sensors_csv(
    py: Python<'_>,
    events_: &Bound<'_, PyAny>,
    tools_: &str,
    path: &str,
    period_min: f64,
    seed: u64,
    steps: &str,
    recipes: &str,
    settings: &str,
    start_min: f64,
    end_min: Option<f64>,
) -> PyResult<(usize, String)> {
    let events = events_of(events_)?;
    let owned = tools(tools_)?;
    let tools: BTreeMap<String, &EquipmentType> = owned.iter().map(|(k, v)| (k.clone(), v)).collect();
    let ctx = context(steps, recipes, settings)?;
    let sampling = {
        let mut v = wafertwin_sensors::Sampling::default();
        v.period_min = period_min;
        v.seed = seed;
        v.start_min = start_min;
        v.end_min = end_min;
        v
    };
    let (n, alarms) = py
        .detach(|| wafertwin_sensors::write_csv(Path::new(path), &events, &tools, &sampling, &ctx))
        .map_err(|e| err("sensors", e))?;
    Ok((n, jsonl(&alarms)))
}

/// Like [`write_sensors_csv`], into a Parquet file.
#[pyfunction]
#[pyo3(signature = (events_, tools_, path, period_min=5.0, seed=0, steps="[]", recipes="[]", settings="[]",
                    start_min=0.0, end_min=None))]
#[allow(clippy::too_many_arguments)]
fn write_sensors_parquet(
    py: Python<'_>,
    events_: &Bound<'_, PyAny>,
    tools_: &str,
    path: &str,
    period_min: f64,
    seed: u64,
    steps: &str,
    recipes: &str,
    settings: &str,
    start_min: f64,
    end_min: Option<f64>,
) -> PyResult<(usize, String)> {
    let events = events_of(events_)?;
    let owned = tools(tools_)?;
    let tools: BTreeMap<String, &EquipmentType> = owned.iter().map(|(k, v)| (k.clone(), v)).collect();
    let ctx = context(steps, recipes, settings)?;
    let sampling = {
        let mut v = wafertwin_sensors::Sampling::default();
        v.period_min = period_min;
        v.seed = seed;
        v.start_min = start_min;
        v.end_min = end_min;
        v
    };
    let (n, alarms) = py
        .detach(|| wafertwin_parquet::write_readings(Path::new(path), &events, &tools, &sampling, &ctx))
        .map_err(|e| err("sensors", e))?;
    Ok((n, jsonl(&alarms)))
}

/// Sensor readings, collected: (readings as a JSON array, alarm events as JSONL).
#[pyfunction]
#[pyo3(signature = (events_, tools_, period_min=5.0, seed=0, steps="[]", recipes="[]", settings="[]",
                    start_min=0.0, end_min=None))]
#[allow(clippy::too_many_arguments)]
fn readings(
    py: Python<'_>,
    events_: &Bound<'_, PyAny>,
    tools_: &str,
    period_min: f64,
    seed: u64,
    steps: &str,
    recipes: &str,
    settings: &str,
    start_min: f64,
    end_min: Option<f64>,
) -> PyResult<(String, String)> {
    let events = events_of(events_)?;
    let owned = tools(tools_)?;
    let tools: BTreeMap<String, &EquipmentType> = owned.iter().map(|(k, v)| (k.clone(), v)).collect();
    let ctx = context(steps, recipes, settings)?;
    let sampling = {
        let mut v = wafertwin_sensors::Sampling::default();
        v.period_min = period_min;
        v.seed = seed;
        v.start_min = start_min;
        v.end_min = end_min;
        v
    };
    let (rows, alarms) =
        py.detach(|| wafertwin_sensors::readings(&events, &tools, &sampling, &ctx)).map_err(|e| err("sensors", e))?;
    Ok((to_json(&rows), jsonl(&alarms)))
}

/// One row per (tool, sensor) with that tool's gain and offset, as a JSON array.
#[pyfunction]
#[pyo3(signature = (tools_, seed=0))]
fn sensor_catalog(tools_: &str, seed: u64) -> PyResult<String> {
    let owned = tools(tools_)?;
    let tools: BTreeMap<String, &EquipmentType> = owned.iter().map(|(k, v)| (k.clone(), v)).collect();
    Ok(to_json(&wafertwin_sensors::sensor_catalog(&tools, seed).map_err(|e| err("sensors", e))?))
}

/// How well sensor alarms foretell failures, per equipment type (JSON array of `AlarmStats`).
#[pyfunction]
fn alarm_stats(events_: &Bound<'_, PyAny>, alarms_: &Bound<'_, PyAny>, tools_: &str) -> PyResult<String> {
    let (events, alarms) = (events_of(events_)?, events_of(alarms_)?);
    let owned = tools(tools_)?;
    let tools: BTreeMap<String, &EquipmentType> = owned.iter().map(|(k, v)| (k.clone(), v)).collect();
    Ok(to_json(&wafertwin_sensors::alarm_stats(&events, &alarms, &tools)))
}

/// The share of a linked drift sensor's ageing its APC cancels, per equipment type (JSON array of `ApcShare`).
#[pyfunction]
fn drift_apc_shares(py: Python<'_>, events_: &Bound<'_, PyAny>, tools_: &str) -> PyResult<String> {
    let events = events_of(events_)?;
    let owned = tools(tools_)?;
    py.detach(|| {
        let tools: BTreeMap<String, &EquipmentType> = owned.iter().map(|(k, v)| (k.clone(), v)).collect();
        let index = wafertwin_sensors::SensorIndex::of(&events, &tools);
        Ok(to_json(&wafertwin_sensors::drift_apc_shares(&index, &tools).map_err(|e| err("sensors", e))?))
    })
}

/// KPIs of an event stream (JSONL); `tool_group_of` is a JSON object tool id -> group.
/// `due_allowance_min` (JSON object product -> minutes, from [`due_allowances`])
/// adds the delivery KPIs. Returns `kpis.json` text.
#[pyfunction]
#[pyo3(signature = (events_, tool_group_of=None, due_allowance_min=None))]
fn kpis(
    py: Python<'_>,
    events_: &Bound<'_, PyAny>,
    tool_group_of: Option<&str>,
    due_allowance_min: Option<&str>,
) -> PyResult<String> {
    let events = events_of(events_)?;
    let map: Option<BTreeMap<String, String>> =
        tool_group_of.map(serde_json::from_str).transpose().map_err(|e| err("tool_group_of", e))?;
    let allowance: Option<BTreeMap<String, f64>> =
        due_allowance_min.map(serde_json::from_str).transpose().map_err(|e| err("due_allowance_min", e))?;
    let k = py
        .detach(|| match &allowance {
            Some(a) => wafertwin_analytics::with_delivery(&events, map.as_ref(), wafertwin_cli::due_of(a)),
            None => wafertwin_analytics::compute(&events, map.as_ref()),
        })
        .map_err(|e| err("analytics", e))?;
    Ok(wafertwin_analytics::to_json(&k))
}

/// The logs to fit together: `first` and `more`, each events as [`events_of`] takes them; those numbered
/// in `carry_on` (`first` is 0) are joined to the one before.
fn logs_of(
    py: Python<'_>,
    first: &Bound<'_, PyAny>,
    more: Option<Vec<Bound<'_, PyAny>>>,
    carry_on: &[usize],
    start_ages: Option<&str>,
    in_use: bool,
    service: Option<&str>,
) -> PyResult<Vec<wafertwin_analytics::FailureLog>> {
    let served: Vec<BTreeMap<String, wafertwin_analytics::Service>> =
        service.map(serde_json::from_str).transpose().map_err(|e| err("service", e))?.unwrap_or_default();
    if let Some((tool, _)) = served.iter().flatten().find(|(_, s)| !s.is_valid()) {
        return Err(PyValueError::new_err(format!("service of {tool}: the start must be below the end")));
    }
    let mut unserved: Vec<std::collections::BTreeSet<String>> =
        served.iter().map(|a| a.keys().cloned().collect()).collect();
    let ages: Vec<BTreeMap<String, f64>> =
        start_ages.map(serde_json::from_str).transpose().map_err(|e| err("start_ages", e))?.unwrap_or_default();
    if let Some((k, a)) = ages.iter().flatten().find(|(_, a)| !(**a >= 0.0 && a.is_finite())) {
        return Err(PyValueError::new_err(format!("start age of {k}: {a} h")));
    }
    let mut unseen: Vec<std::collections::BTreeSet<String>> =
        ages.iter().map(|a| a.keys().cloned().collect()).collect();
    let n = 1 + more.as_ref().map_or(0, Vec::len);
    if let Some(i) = carry_on.iter().find(|&&i| i == 0 || i >= n) {
        return Err(PyValueError::new_err(format!("carry_on {i} is not one of more_logs (1 to {})", n - 1)));
    }
    if ages.len() > 1 && ages.len() != n {
        return Err(PyValueError::new_err(format!("start_ages has {} maps for {n} logs", ages.len())));
    }
    if served.len() > 1 && served.len() != n {
        return Err(PyValueError::new_err(format!("service has {} maps for {n} logs", served.len())));
    }
    let mut logs = Vec::<wafertwin_analytics::FailureLog>::with_capacity(n);
    for (i, o) in std::iter::once(first).chain(more.iter().flatten()).enumerate() {
        let events = events_of(o)?;
        let log = py.detach(|| wafertwin_analytics::FailureLog::of(&events));
        let log = if in_use { log.in_use() } else { log };
        let at = if ages.len() == 1 { 0 } else { i };
        let log = match ages.get(at) {
            Some(a) => {
                unseen[at].retain(|tool| !log.has(tool));
                log.aged(a.clone())
            }
            None => log,
        };
        let at = if served.len() == 1 { 0 } else { i };
        let log = match served.get(at) {
            Some(s) => {
                unserved[at].retain(|tool| !log.has(tool));
                log.serving(s.clone())
            }
            None => log,
        };
        let log = if carry_on.contains(&i) {
            let before = logs.pop().expect("a log before it");
            before.then(log).map_err(|e| PyValueError::new_err(format!("log {i}: {e}")))?
        } else {
            log
        };
        logs.push(log);
    }
    if let Some(tool) = unseen.iter().flatten().next() {
        return Err(pyo3::exceptions::PyKeyError::new_err(format!(
            "start age of {tool:?}: no such tool in the events"
        )));
    }
    if let Some(tool) = unserved.iter().flatten().next() {
        return Err(pyo3::exceptions::PyKeyError::new_err(format!("service of {tool:?}: no such tool in the events")));
    }
    Ok(logs)
}

/// Tools that fail more often than the others of their key (`fits`: JSON list of `FailureFit`;
/// `wafertwin_analytics::frequent_failers`), as a JSON list.
#[pyfunction]
fn frequent_failers(fits: &str, alpha: f64) -> PyResult<String> {
    let fits: Vec<wafertwin_analytics::FailureFit> = serde_json::from_str(fits).map_err(|e| err("fits", e))?;
    Ok(to_json(&wafertwin_analytics::frequent_failers(&fits, alpha)))
}

/// Tools that may have been taken out of service (`wafertwin_analytics::silent_tools`) in the logs
/// that `events_`, `more_logs`, `carry_on` and `service` give as for `fit_failures`. Returns a JSON array.
#[pyfunction]
#[pyo3(signature = (events_, alpha=0.05, more_logs=None, carry_on=vec![], service=None))]
fn silent_tools(
    py: Python<'_>,
    events_: &Bound<'_, PyAny>,
    alpha: f64,
    more_logs: Option<Vec<Bound<'_, PyAny>>>,
    carry_on: Vec<usize>,
    service: Option<&str>,
) -> PyResult<String> {
    let logs = logs_of(py, events_, more_logs, &carry_on, None, false, service)?;
    Ok(to_json(&wafertwin_analytics::silent_tools(&logs, alpha)))
}

/// A tool or key that is not there as a `KeyError`, other errors of the fits as a `ValueError`.
fn fit_err(e: wafertwin_analytics::AnalyticsError) -> PyErr {
    use wafertwin_analytics::AnalyticsError::{UnknownKey, UnknownTool};
    match e {
        UnknownTool(_) | UnknownKey(_) => pyo3::exceptions::PyKeyError::new_err(e.to_string()),
        e => err("analytics", e),
    }
}

/// Failure models fitted to an event stream (`wafertwin_analytics::fit_failures`);
/// `key_of` is a JSON object tool id -> key; `pm_clock` "stops" or "runs"
/// (the failure clock during PMs); `restoration` a known restoration in
/// 0..=1 (None: fitted); `restorations` a JSON object key -> known
/// restoration, over `restoration`; `major_mttr_h` one key -> known mean
/// hours of a major repair; `more_logs` further logs (events each) fitted
/// together with the first, those numbered in `carry_on` (from 1) each carrying on
/// the one before (`FailureLog::then`); `start_ages` a JSON array of objects tool id
/// -> hours of age where its log begins, one for all logs or one per log
/// (`FailureLog::aged`), `in_use`: the other tools' ages are not known
/// (`FailureLog::in_use`); `service` a JSON array of objects tool id -> {"from_h", "to_h"}, one or
/// one per log (`FailureLog::serving`). Returns a JSON array.
#[pyfunction]
#[pyo3(signature = (events_, key_of=None, pm_clock="stops", restoration=None, restorations=None, major_mttr_h=None, more_logs=None, carry_on=vec![], start_ages=None, in_use=false, service=None, set_apart=None))]
#[allow(clippy::too_many_arguments)]
fn fit_failures(
    py: Python<'_>,
    events_: &Bound<'_, PyAny>,
    key_of: Option<&str>,
    pm_clock: &str,
    restoration: Option<f64>,
    restorations: Option<&str>,
    major_mttr_h: Option<&str>,
    more_logs: Option<Vec<Bound<'_, PyAny>>>,
    carry_on: Vec<usize>,
    start_ages: Option<&str>,
    in_use: bool,
    service: Option<&str>,
    set_apart: Option<f64>,
) -> PyResult<String> {
    let logs = logs_of(py, events_, more_logs, &carry_on, start_ages, in_use, service)?;
    let map: Option<BTreeMap<String, String>> =
        key_of.map(serde_json::from_str).transpose().map_err(|e| err("key_of", e))?;
    let clock = match pm_clock {
        "stops" => wafertwin_analytics::PmClock::Stops,
        "runs" => wafertwin_analytics::PmClock::Runs,
        other => return Err(PyValueError::new_err(format!("pm_clock: {other:?} is not stops or runs"))),
    };
    if restoration.is_some_and(|r| !(0.0..=1.0).contains(&r)) {
        return Err(PyValueError::new_err(format!("restoration {} not in [0, 1]", restoration.unwrap_or_default())));
    }
    let known = restorations_of(restorations)?;
    let major = major_mttr_of(major_mttr_h)?;
    let options = wafertwin_analytics::FitOptions::default().with(|o| {
        o.pm_clock = clock;
        o.restoration = restoration;
        o.restorations = known;
        o.major_mttr_h = major;
        o.set_apart = set_apart;
    });
    let fits = py.detach(|| wafertwin_analytics::fit_failures_in(&logs, map.as_ref(), &options)).map_err(fit_err)?;
    Ok(to_json(&fits))
}

/// Failure models per key with the PM clock and restoration chosen by
/// `criterion` ("aic" or "bic"; `wafertwin_analytics::select_failure_models_in`);
/// `key_of`, `restorations` (a key compares the two clocks at it) and
/// `major_mttr_h`, `more_logs`, `carry_on`, `start_ages`, `in_use` and `service` as for `fit_failures`. Returns a JSON array.
#[pyfunction]
#[pyo3(signature = (events_, key_of=None, criterion="aic", restorations=None, major_mttr_h=None, more_logs=None, carry_on=vec![], start_ages=None, in_use=false, service=None, set_apart=None))]
#[allow(clippy::too_many_arguments)]
fn select_failure_models(
    py: Python<'_>,
    events_: &Bound<'_, PyAny>,
    key_of: Option<&str>,
    criterion: &str,
    restorations: Option<&str>,
    major_mttr_h: Option<&str>,
    more_logs: Option<Vec<Bound<'_, PyAny>>>,
    carry_on: Vec<usize>,
    start_ages: Option<&str>,
    in_use: bool,
    service: Option<&str>,
    set_apart: Option<f64>,
) -> PyResult<String> {
    let criterion = match criterion {
        "aic" => wafertwin_analytics::Criterion::Aic,
        "bic" => wafertwin_analytics::Criterion::Bic,
        other => return Err(PyValueError::new_err(format!("criterion: aic or bic, not {other}"))),
    };
    let logs = logs_of(py, events_, more_logs, &carry_on, start_ages, in_use, service)?;
    let map: Option<BTreeMap<String, String>> =
        key_of.map(serde_json::from_str).transpose().map_err(|e| err("key_of", e))?;
    let known = restorations_of(restorations)?;
    let major = major_mttr_of(major_mttr_h)?;
    let options = wafertwin_analytics::SelectOptions::default().with(|o| {
        o.criterion = criterion;
        o.restorations = known;
        o.major_mttr_h = major;
        o.set_apart = set_apart;
    });
    let s =
        py.detach(|| wafertwin_analytics::select_failure_models_in(&logs, map.as_ref(), &options)).map_err(fit_err)?;
    Ok(to_json(&s))
}

/// Known restorations per key from a JSON object, each in 0..=1.
fn restorations_of(js: Option<&str>) -> PyResult<BTreeMap<String, f64>> {
    let known: BTreeMap<String, f64> =
        js.map(serde_json::from_str).transpose().map_err(|e| err("restorations", e))?.unwrap_or_default();
    if let Some((k, r)) = known.iter().find(|(_, r)| !(0.0..=1.0).contains(*r)) {
        return Err(PyValueError::new_err(format!("restoration of {k}: {r} not in [0, 1]")));
    }
    Ok(known)
}

/// Known mean hours of a major repair per key from a JSON object, each above 0.
fn major_mttr_of(js: Option<&str>) -> PyResult<BTreeMap<String, f64>> {
    let known: BTreeMap<String, f64> =
        js.map(serde_json::from_str).transpose().map_err(|e| err("major_mttr_h", e))?.unwrap_or_default();
    if let Some((k, h)) = known.iter().find(|(_, h)| !(**h > 0.0 && h.is_finite())) {
        return Err(PyValueError::new_err(format!("major_mttr_h of {k}: {h} hours")));
    }
    Ok(known)
}

/// How much the PMs of each key's tools fall together (`wafertwin_analytics::pm_overlaps`);
/// `key_of`, `more_logs`, `carry_on` and `service` as for `fit_failures`. Returns a JSON array of
/// the overlaps, each with `clustered`.
#[pyfunction]
#[pyo3(signature = (events_, key_of=None, more_logs=None, carry_on=vec![], service=None))]
fn pm_overlaps(
    py: Python<'_>,
    events_: &Bound<'_, PyAny>,
    key_of: Option<&str>,
    more_logs: Option<Vec<Bound<'_, PyAny>>>,
    carry_on: Vec<usize>,
    service: Option<&str>,
) -> PyResult<String> {
    let logs = logs_of(py, events_, more_logs, &carry_on, None, false, service)?;
    let map: Option<BTreeMap<String, String>> =
        key_of.map(serde_json::from_str).transpose().map_err(|e| err("key_of", e))?;
    let found = py.detach(|| wafertwin_analytics::pm_overlaps_in(&logs, map.as_ref())).map_err(fit_err)?;
    Ok(to_json(&found.iter().map(overlap_js).collect::<Vec<_>>()))
}

/// An overlap as JSON, with `clustered`.
fn overlap_js(o: &wafertwin_analytics::PmOverlap) -> Value {
    let mut v = serde_json::to_value(o).expect("overlaps serialize");
    v["clustered"] = json!(o.is_clustered());
    v
}

/// Mean repair and PM hours per key (`wafertwin_analytics::down_times`);
/// `key_of`, `more_logs`, `carry_on` and `service` as for `fit_failures`. Returns a JSON array.
#[pyfunction]
#[pyo3(signature = (events_, key_of=None, more_logs=None, carry_on=vec![], service=None, fits=None))]
#[allow(clippy::too_many_arguments)]
fn down_times(
    py: Python<'_>,
    events_: &Bound<'_, PyAny>,
    key_of: Option<&str>,
    more_logs: Option<Vec<Bound<'_, PyAny>>>,
    carry_on: Vec<usize>,
    service: Option<&str>,
    fits: Option<&str>,
) -> PyResult<String> {
    let logs = logs_of(py, events_, more_logs, &carry_on, None, false, service)?;
    let map: Option<BTreeMap<String, String>> =
        key_of.map(serde_json::from_str).transpose().map_err(|e| err("key_of", e))?;
    let fits: Vec<wafertwin_analytics::FailureFit> =
        fits.map(serde_json::from_str).transpose().map_err(|e| err("fits", e))?.unwrap_or_default();
    let d = py.detach(|| wafertwin_analytics::down_times_of(&logs, map.as_ref(), &fits)).map_err(fit_err)?;
    Ok(to_json(&d))
}

/// p-value of "the tools were new where the logs begin" over all `fits` (a JSON array of
/// `FailureFit`; `wafertwin_analytics::combined_start_p`).
#[pyfunction]
fn combined_start_p(fits: &str) -> PyResult<Option<f64>> {
    let fits: Vec<wafertwin_analytics::FailureFit> = serde_json::from_str(fits).map_err(|e| err("fits", e))?;
    Ok(wafertwin_analytics::combined_start_p(&fits))
}

/// A PM interval planned from a failure fit (`wafertwin_analytics::plan_pm`):
/// `fit` one `FailureFit` as JSON; `mttr_h`, `pm_h` the hours a failure and
/// a PM keep the tool down; `restoration` (None: the fit's, else 1); `group` a
/// `PmGroup` as JSON to plan for its work's wait. Returns the `PmPlan` as JSON.
#[pyfunction]
#[pyo3(signature = (fit, mttr_h, pm_h, restoration=None, pm_clock="stops", alpha=0.05, cycles=20_000, seed=0, group=None))]
#[allow(clippy::too_many_arguments)]
fn plan_pm(
    py: Python<'_>,
    fit: &str,
    mttr_h: f64,
    pm_h: f64,
    restoration: Option<f64>,
    pm_clock: &str,
    alpha: f64,
    cycles: u32,
    seed: u64,
    group: Option<&str>,
) -> PyResult<String> {
    let fit: wafertwin_analytics::FailureFit = serde_json::from_str(fit).map_err(|e| err("fit", e))?;
    let clock = match pm_clock {
        "stops" => wafertwin_analytics::PmClock::Stops,
        "runs" => wafertwin_analytics::PmClock::Runs,
        other => return Err(PyValueError::new_err(format!("pm_clock: {other:?} is not stops or runs"))),
    };
    if restoration.is_some_and(|r| !(0.0..=1.0).contains(&r)) {
        return Err(PyValueError::new_err(format!("restoration {} not in [0, 1]", restoration.unwrap_or_default())));
    }
    if !(mttr_h >= 0.0 && pm_h >= 0.0 && cycles > 0) {
        return Err(PyValueError::new_err("mttr_h and pm_h must be >= 0, cycles > 0"));
    }
    let group = group
        .map(|g| serde_json::from_str::<wafertwin_analytics::PmGroup>(g).map_err(|e| err("group", e)))
        .transpose()?;
    if group.is_some_and(|g| !g.is_valid()) {
        return Err(PyValueError::new_err("group: tools must be at least 1, load >= 0, job_h > 0"));
    }
    let options = wafertwin_analytics::PmPlanOptions::new(mttr_h, pm_h).with(|o| {
        o.restoration = restoration;
        o.pm_clock = clock;
        o.alpha = alpha;
        o.cycles = cycles;
        o.seed = seed;
        o.group = group;
    });
    Ok(to_json(&py.detach(|| wafertwin_analytics::plan_pm(&fit, &options))))
}

/// An equipment type (JSON) failing and repaired as a failure fit (JSON)
/// found it (`wafertwin_analytics::apply_fit_at`; `bound` "low" or "high":
/// the major failures at that end of the 95 % interval of their cost), with the
/// tools of the fits `apart` (JSON each) in its `tools`. Returns JSON.
#[pyfunction]
#[pyo3(signature = (equipment_, fit, alpha=0.05, bound="fitted", apart=None))]
fn apply_fit(equipment_: &str, fit: &str, alpha: f64, bound: &str, apart: Option<Vec<String>>) -> PyResult<String> {
    let eq: EquipmentType = wafertwin_core::from_json(equipment_).map_err(|e| err("equipment", e))?;
    let fit: wafertwin_analytics::FailureFit = serde_json::from_str(fit).map_err(|e| err("fit", e))?;
    let bound = match bound {
        "low" => wafertwin_analytics::Bound::Low,
        "fitted" => wafertwin_analytics::Bound::Fitted,
        "high" => wafertwin_analytics::Bound::High,
        other => return Err(PyValueError::new_err(format!("bound: low, fitted or high, not {other:?}"))),
    };
    let apart = apart.unwrap_or_default().into_iter().map(|f| serde_json::from_str(&f).map_err(|e| err("apart", e)));
    let apart = apart.collect::<PyResult<Vec<wafertwin_analytics::FailureFit>>>()?;
    if let Some(f) = apart.iter().find(|f| f.apart.is_none() || f.base_key() != fit.key) {
        let e = format!("{:?} is not the fit of a tool set apart from {:?}", f.key, fit.key);
        return Err(PyValueError::new_err(e));
    }
    Ok(to_json(&wafertwin_analytics::apply_fits_at(&eq, &fit, &apart, alpha, bound)))
}

/// Each product's flow allowance in minutes (due = release + allowance), as
/// the simulator computes it. Returns a JSON object product -> minutes.
#[pyfunction]
fn due_allowances(products: &str, routes_: &str) -> PyResult<String> {
    let products: Vec<ProductSpec> = list("products", products)?;
    Ok(to_json(&wafertwin_sim::due_allowances(&products, &routes(routes_)?)))
}

/// The `.usda` text of a layout. `templates` adds the built-in sensor sets
/// (Python: `sensors_of=wafertwin.sensors.sensors_for`).
#[pyfunction]
#[pyo3(signature = (layout, equipment_="[]", amhs=None, templates=false))]
fn usda(layout: &str, equipment_: &str, amhs: Option<&str>, templates: bool) -> PyResult<String> {
    let layout: Layout = one("layout", layout)?;
    let eq = equipment(equipment_)?;
    let amhs: Option<AmhsGraph> = amhs.map(|a| one("amhs", a)).transpose()?;
    let of = |e: &EquipmentType| wafertwin_sensors::sensors_for(Some(e)).map_err(|x| x.to_string());
    let of: Option<wafertwin_layout::SensorsOf<'_>> = templates.then_some(&of);
    wafertwin_layout::usda_text(&layout, &eq, amhs.as_ref(), of).map_err(|e| err("usd", e))
}

/// `scene.json` text for the web viewer.
#[pyfunction]
#[pyo3(signature = (layout, events_, equipment_="[]", amhs=None))]
fn scene(layout: &str, events_: &Bound<'_, PyAny>, equipment_: &str, amhs: Option<&str>) -> PyResult<String> {
    let layout: Layout = one("layout", layout)?;
    let events = events_of(events_)?;
    let eq = equipment(equipment_)?;
    let amhs: Option<AmhsGraph> = amhs.map(|a| one("amhs", a)).transpose()?;
    Ok(wafertwin_viewer::scene_json(&layout, &events, &{
        let mut v = ExportContext::default();
        v.equipment = &eq;
        v.amhs = amhs.as_ref();
        v
    }))
}

/// The options of [`run`] and [`tune`] (`wafertwin_cli::Options`).
#[pyclass(frozen, module = "wafertwin._engine")]
struct RunOptions(wafertwin_cli::Options);

/// The run options from their keywords: the arguments of `run` after `out`.
#[pyfunction]
#[pyo3(signature = (horizon_h=336.0, failures=true, sensor_period_min=5.0, seed=0,
                    target_utilization=0.85, layout=None, parquet=false, scene_hours=None, vehicles=None,
                    stocker=false, intrabay=false, rail_blocking_m=None, ports_on_line=false,
                    solver="bay-grid", bay_buffer=None, stocker_lots=0, stocker_handling_min=0.0,
                    stocker_cranes=1, hold_at_origin=false, layout_rows=None,
                    batch_policy="max_wait", look_ahead_steps=1, batch_wait_weight=0.0, dispatch_rule=None, conwip=None,
                    bottleneck_h=None, bottleneck=None, stream=false, port_lots=0, smat=None,
                    alarms_apart=false, reserve_ahead=false, transport_min=None, transport_offset_min=0.0, deliver_to_tool_bay=false, send_to_free_tool=false, pre_dispatch=false, intrabay_vehicles=0,
                    intrabay_blocking_m=None, intrabay_ports_on_line=false,
                    single_track=false, intrabay_single_track=false, lanes=1, intrabay_lanes=1, port_lanes=None,
                    vehicle_accel_m_s2=None, vehicle_decel_m_s2=None, equipment=None, pm_stagger=false, release_factor=1.0, pm_window_h=None))]
#[allow(clippy::too_many_arguments)]
fn run_options(
    horizon_h: f64,
    failures: bool,
    sensor_period_min: f64,
    seed: u64,
    target_utilization: f64,
    layout: Option<&str>,
    parquet: bool,
    scene_hours: Option<f64>,
    vehicles: Option<u32>,
    stocker: bool,
    intrabay: bool,
    rail_blocking_m: Option<f64>,
    ports_on_line: bool,
    solver: &str,
    bay_buffer: Option<u32>,
    stocker_lots: u32,
    stocker_handling_min: f64,
    stocker_cranes: u32,
    hold_at_origin: bool,
    layout_rows: Option<String>,
    batch_policy: &str,
    look_ahead_steps: u32,
    batch_wait_weight: f64,
    dispatch_rule: Option<String>,
    conwip: Option<u32>,
    bottleneck_h: Option<f64>,
    bottleneck: Option<String>,
    stream: bool,
    port_lots: u32,
    smat: Option<String>,
    alarms_apart: bool,
    reserve_ahead: bool,
    transport_min: Option<f64>,
    transport_offset_min: f64,
    deliver_to_tool_bay: bool,
    send_to_free_tool: bool,
    pre_dispatch: bool,
    intrabay_vehicles: u32,
    intrabay_blocking_m: Option<f64>,
    intrabay_ports_on_line: bool,
    single_track: bool,
    intrabay_single_track: bool,
    lanes: u32,
    intrabay_lanes: u32,
    port_lanes: Option<u32>,
    vehicle_accel_m_s2: Option<f64>,
    vehicle_decel_m_s2: Option<f64>,
    equipment: Option<&str>,
    pm_stagger: bool,
    release_factor: f64,
    pm_window_h: Option<f64>,
) -> PyResult<RunOptions> {
    let equipment = equipment
        .map(wafertwin_cli::equipment_from_json)
        .transpose()
        .map_err(|e| PyValueError::new_err(format!("equipment: {e}")))?
        .unwrap_or_default();
    let layout: Option<Layout> = layout.map(|l| one("layout", l)).transpose()?;
    let format = if parquet { wafertwin_cli::Format::Parquet } else { wafertwin_cli::Format::Text };
    let opts = {
        let mut v = wafertwin_cli::Options::default();
        v.horizon_h = horizon_h;
        v.failures = failures;
        v.sensor_period_min = sensor_period_min;
        v.seed = seed;
        v.target_utilization = target_utilization;
        v.layout = layout;
        v.format = format;
        v.scene_hours = scene_hours;
        v.vehicles = vehicles;
        v.stocker = stocker;
        v.intrabay = intrabay;
        v.rail_blocking_m = rail_blocking_m;
        v.ports_on_line = ports_on_line;
        v.solver = solver.into();
        v.bay_buffer = bay_buffer;
        v.stocker_lots = stocker_lots;
        v.stocker_handling_min = stocker_handling_min;
        v.stocker_cranes = stocker_cranes;
        v.hold_at_origin = hold_at_origin;
        v.layout_rows = layout_rows;
        v.batch_policy = serde_json::from_value(serde_json::Value::String(batch_policy.into()))
            .map_err(|e| err("batch_policy", e))?;
        v.look_ahead_steps = look_ahead_steps;
        v.batch_wait_weight = batch_wait_weight;
        v.dispatch_rule = dispatch_rule;
        v.conwip = conwip;
        v.bottleneck_h = bottleneck_h;
        v.bottleneck = bottleneck;
        v.stream = stream;
        v.port_lots = port_lots;
        v.smat = smat.map(std::path::PathBuf::from);
        v.alarms_apart = alarms_apart;
        v.reserve_ahead = reserve_ahead;
        v.pm_stagger = pm_stagger;
        v.pm_window_h = pm_window_h;
        v.release_factor = release_factor;
        v.transport_min = transport_min;
        v.transport_offset_min = transport_offset_min;
        v.deliver_to_tool_bay = deliver_to_tool_bay;
        v.send_to_free_tool = send_to_free_tool;
        v.pre_dispatch = pre_dispatch;
        v.intrabay_vehicles = intrabay_vehicles;
        v.intrabay_blocking_m = intrabay_blocking_m;
        v.intrabay_ports_on_line = intrabay_ports_on_line;
        v.single_track = single_track;
        v.intrabay_single_track = intrabay_single_track;
        v.lanes = lanes;
        v.intrabay_lanes = intrabay_lanes;
        v.port_lanes = port_lanes;
        v.vehicle_accel_m_s2 = vehicle_accel_m_s2;
        v.vehicle_decel_m_s2 = vehicle_decel_m_s2;
        v.equipment = equipment;
        v
    };
    Ok(RunOptions(opts))
}

/// The options from `run`'s keywords.
fn options_of(py: Python<'_>, kwargs: Option<&Bound<'_, pyo3::types::PyDict>>) -> PyResult<wafertwin_cli::Options> {
    let f = wrap_pyfunction!(run_options, py)?;
    let o = f.call((), kwargs)?;
    Ok(o.cast::<RunOptions>()?.get().0.clone())
}

/// The whole example run (`wafertwin run`): writes the outputs into `out` and
/// returns the report lines. The keywords are those of `run_options`.
#[pyfunction]
#[pyo3(signature = (spec, out, **kwargs))]
fn run(
    py: Python<'_>,
    spec: &str,
    out: &str,
    kwargs: Option<&Bound<'_, pyo3::types::PyDict>>,
) -> PyResult<Vec<String>> {
    let opts = options_of(py, kwargs)?;
    let summary =
        py.detach(|| wafertwin_cli::run_example(Path::new(spec), Path::new(out), &opts)).map_err(|e| err("run", e))?;
    Ok(wafertwin_cli::report(&summary))
}

/// A trial as JSON: its means, runs and 95 % half-widths.
fn trial_js(t: &wafertwin_cli::Trial) -> Value {
    let runs: Vec<Value> = t
        .runs
        .iter()
        .map(|r| {
            json!({"seed": r.seed, "shipped": r.shipped, "cycle_time_h": r.cycle_time_h,
                   "lead_time_h": r.lead_time_h, "wip_end": r.wip_end})
        })
        .collect();
    json!({
        "limit": t.limit, "shipped": t.shipped, "cycle_time_h": t.cycle_time_h,
        "lead_time_h": t.lead_time_h, "wip_end": t.wip_end, "feasible": t.feasible, "runs": runs,
        "ci95": {
            "shipped": t.ci95(|r| Some(r.shipped as f64)),
            "cycle_time_h": t.ci95(|r| r.cycle_time_h),
            "lead_time_h": t.ci95(|r| r.lead_time_h),
        },
    })
}

/// `wafertwin tune`: searches the release-control limit (`control`
/// "workload" or "conwip") by simulation only and returns the trials, the
/// tightest feasible one and the best (least lead time) as JSON. `seeds`
/// and `max_seeds` (seeds added while a limit is unclear) as in
/// `wafertwin_cli::Tuning`. `progress`
/// gets each trial's JSON as it ends; an exception there is raised after
/// the search. The other keywords are those of `run_options` (not
/// `conwip` or `bottleneck_h`).
#[pyfunction]
#[pyo3(signature = (spec, control="workload", max_loss=0.01, tolerance=0.05, seeds=1, progress=None, max_seeds=0, **kwargs))]
#[allow(clippy::too_many_arguments)]
fn tune(
    py: Python<'_>,
    spec: &str,
    control: &str,
    max_loss: f64,
    tolerance: f64,
    seeds: u32,
    progress: Option<Py<PyAny>>,
    max_seeds: u32,
    kwargs: Option<&Bound<'_, pyo3::types::PyDict>>,
) -> PyResult<String> {
    let opts = options_of(py, kwargs)?;
    if opts.conwip.is_some() || opts.bottleneck_h.is_some() {
        return Err(PyValueError::new_err("tune sets the limit itself: leave out conwip and bottleneck_h"));
    }
    let control = match control {
        "workload" => wafertwin_cli::Control::Workload,
        "conwip" => wafertwin_cli::Control::Conwip,
        other => return Err(PyValueError::new_err(format!("control: {other:?} is not workload or conwip"))),
    };
    let tuning = wafertwin_cli::Tuning::default().with(|t| {
        t.control = control;
        t.max_loss = max_loss;
        t.tolerance = tolerance;
        t.seeds = seeds;
        t.max_seeds = max_seeds;
    });
    let mut failed: Option<PyErr> = None;
    let tuned = py.detach(|| {
        let mut report = |t: &wafertwin_cli::Trial| {
            let (Some(cb), None) = (progress.as_ref(), failed.as_ref()) else { return };
            let text = trial_js(t).to_string();
            if let Err(e) = Python::attach(|py| cb.call1(py, (text,)).map(drop)) {
                failed = Some(e);
            }
        };
        wafertwin_cli::tune_release_with(Path::new(spec), &opts, &tuning, &mut report)
    });
    if let Some(e) = failed {
        return Err(e);
    }
    let tuned = tuned.map_err(|e| PyValueError::new_err(format!("tune: {e}")))?;
    Ok(tuned_js(&tuned).to_string())
}

fn tuned_js(tuned: &wafertwin_cli::Tuned) -> Value {
    json!({
        "trials": tuned.trials.iter().map(trial_js).collect::<Vec<_>>(),
        "tightest": tuned.tightest.as_ref().map(trial_js),
        "best": trial_js(&tuned.best),
    })
}

fn pm_trial_js(t: &wafertwin_cli::PmTrial) -> Value {
    let runs: Vec<Value> =
        t.runs.iter().map(|r| json!({"seed": r.seed, "shipped": r.shipped, "cycle_time_h": r.cycle_time_h})).collect();
    json!({
        "factors": t.factors, "changed": t.changed, "planned": t.planned, "shipped": t.shipped,
        "cycle_time_h": t.cycle_time_h,
        "feasible": t.feasible, "runs": runs,
        "ci95": {"shipped": t.ci95(|r| Some(r.shipped as f64)), "cycle_time_h": t.ci95(|r| r.cycle_time_h)},
    })
}

/// `wafertwin tune-pm`: searches the equipment types' PM intervals by
/// simulation only and returns the trials, the best one and the tuned
/// equipment types (id -> type) as JSON. `types` (default: all with PMs by
/// time or wafers) and `factors` (default 0, 0.5, 0.75, 1.5, 2, 3) as in
/// `wafertwin_cli::PmTuning`, as are `max_seeds` (seeds added while a
/// change is unclear) and `from_plan` (start from PM plans fitted to a run
/// with the PMs as given; `plans` in the result); `campaigns` scales the setup
/// campaigns' minimal runs instead of the PM intervals (`Knob::Campaigns`);
/// `objective` ("cycle_time", "shipped", "shipped_first" or "worth:W": an hour as W lots) is
/// what a change is kept for; `max_stretch` (at least 1) allows no PM
/// interval longer than that times the spec's (longer factors, and 0, are
/// tried at it);
/// `progress` gets each trial's JSON as it ends,
/// an exception there is raised after the search. The other keywords are
/// those of `run_options`.
#[pyfunction]
#[pyo3(signature = (spec, types=None, factors=None, max_loss=0.01, seeds=1, min_gain=0.0, passes=1, confirm_seeds=0, progress=None, max_seeds=0, from_plan=false, campaigns=false, objective="cycle_time", max_stretch=None, plan_group=false, **kwargs))]
#[allow(clippy::too_many_arguments)]
fn tune_pm(
    py: Python<'_>,
    spec: &str,
    types: Option<Vec<String>>,
    factors: Option<Vec<f64>>,
    max_loss: f64,
    seeds: u32,
    min_gain: f64,
    passes: u32,
    confirm_seeds: u32,
    progress: Option<Py<PyAny>>,
    max_seeds: u32,
    from_plan: bool,
    campaigns: bool,
    objective: &str,
    max_stretch: Option<f64>,
    plan_group: bool,
    kwargs: Option<&Bound<'_, pyo3::types::PyDict>>,
) -> PyResult<String> {
    let opts = options_of(py, kwargs)?;
    let objective: wafertwin_cli::Objective =
        objective.parse().map_err(|e: String| PyValueError::new_err(format!("objective: {e}")))?;
    let tuning = wafertwin_cli::PmTuning::default().with(|t| {
        t.objective = objective;
        t.max_stretch = max_stretch;
        t.from_plan = from_plan;
        t.plan_group = plan_group;
        if campaigns {
            t.knob = wafertwin_cli::Knob::Campaigns;
        }
        t.types = types.unwrap_or_default();
        if let Some(f) = factors {
            t.factors = f;
        }
        t.max_loss = max_loss;
        t.seeds = seeds;
        t.min_gain = min_gain;
        t.passes = passes;
        t.confirm_seeds = confirm_seeds;
        t.max_seeds = max_seeds;
    });
    let mut failed: Option<PyErr> = None;
    let tuned = py.detach(|| {
        let mut report = |t: &wafertwin_cli::PmTrial| {
            let (Some(cb), None) = (progress.as_ref(), failed.as_ref()) else { return };
            let text = pm_trial_js(t).to_string();
            if let Err(e) = Python::attach(|py| cb.call1(py, (text,)).map(drop)) {
                failed = Some(e);
            }
        };
        wafertwin_cli::tune_pm(Path::new(spec), &opts, &tuning, &mut report)
    });
    if let Some(e) = failed {
        return Err(e);
    }
    let tuned = tuned.map_err(|e| PyValueError::new_err(format!("tune_pm: {e}")))?;
    let trials: Vec<Value> = tuned.trials.iter().map(pm_trial_js).collect();
    let confirmed = tuned.confirmed.as_ref().map(|(g, b)| json!({"given": pm_trial_js(g), "best": pm_trial_js(b)}));
    Ok(json!({"trials": trials, "best": pm_trial_js(&tuned.best), "equipment": tuned.equipment,
              "confirmed": confirmed, "plans": tuned.plans, "wafers_per_h": tuned.wafers_per_h})
    .to_string())
}

/// `wafertwin downtime`: what each cause of downtime costs. Takes the PMs
/// (by time or wafers), the failures or the setup times away from each
/// equipment type in turn, and from all at once, on the same `seeds` seeds; returns JSON
/// `{"baseline": {...}, "costs": [...]}`, each cost with `type` (None: all
/// types), `cause`, `tools`, `cycle_time_h` (with minus without, paired),
/// `shipped` (without minus with) and their `ci95`. `types` and `causes`
/// ("pm", "failures", "setups") default to all; `progress` gets each cost's JSON as
/// it ends, an exception there is raised after the runs. The other
/// keywords are those of `run_options`.
#[pyfunction]
#[pyo3(signature = (spec, types=None, causes=None, seeds=3, progress=None, **kwargs))]
fn downtime(
    py: Python<'_>,
    spec: &str,
    types: Option<Vec<String>>,
    causes: Option<Vec<String>>,
    seeds: u32,
    progress: Option<Py<PyAny>>,
    kwargs: Option<&Bound<'_, pyo3::types::PyDict>>,
) -> PyResult<String> {
    let opts = options_of(py, kwargs)?;
    let causes: Vec<wafertwin_cli::Cause> = causes
        .unwrap_or_default()
        .iter()
        .map(|c| c.parse().map_err(|e: String| PyValueError::new_err(format!("causes: {e}"))))
        .collect::<PyResult<_>>()?;
    let options = wafertwin_cli::DowntimeOptions::default().with(|o| {
        o.types = types.unwrap_or_default();
        o.causes = causes;
        o.seeds = seeds;
    });
    let cost_js = |c: &wafertwin_cli::DowntimeCost| {
        json!({"type": c.type_id, "cause": c.cause.name(), "tools": c.tools,
               "cycle_time_h": c.cycle_time_h, "shipped": c.shipped,
               "ci95": {"cycle_time_h": c.cycle_time_ci95, "shipped": c.shipped_ci95},
               "runs": runs_js(&c.runs)})
    };
    let mut failed: Option<PyErr> = None;
    let done = py.detach(|| {
        let mut report = |c: &wafertwin_cli::DowntimeCost| {
            let (Some(cb), None) = (progress.as_ref(), failed.as_ref()) else { return };
            let text = cost_js(c).to_string();
            if let Err(e) = Python::attach(|py| cb.call1(py, (text,)).map(drop)) {
                failed = Some(e);
            }
        };
        wafertwin_cli::downtime_costs(Path::new(spec), &opts, &options, &mut report)
    });
    if let Some(e) = failed {
        return Err(e);
    }
    let d = done.map_err(|e| PyValueError::new_err(format!("downtime: {e}")))?;
    let costs: Vec<Value> = d.costs.iter().map(cost_js).collect();
    Ok(json!({"baseline": {"shipped": d.shipped(), "cycle_time_h": d.cycle_time_h(), "runs": runs_js(&d.baseline)},
              "costs": costs})
    .to_string())
}

/// The `cases` of `break_even` and `load_curve`: name -> equipment types as
/// JSON (`{type id: equipment type}`).
fn cases_of(cases: Option<&Bound<'_, pyo3::types::PyDict>>) -> PyResult<Vec<wafertwin_cli::EquipmentCase>> {
    let mut out = Vec::new();
    for (name, text) in cases.into_iter().flat_map(|d| d.iter()) {
        let (name, text): (String, String) = (name.extract()?, text.extract()?);
        let types = wafertwin_cli::equipment_from_json(&text)
            .map_err(|e| PyValueError::new_err(format!("case {name}: {e}")))?;
        out.push((name, types));
    }
    Ok(out)
}

/// A verdict over cases: "better", "worse", "depends" or "unsettled".
fn verdict_js(v: Option<wafertwin_cli::Verdict>) -> Value {
    use wafertwin_cli::Verdict;
    match v {
        None => Value::Null,
        Some(Verdict::Holds(true)) => "better".into(),
        Some(Verdict::Holds(false)) => "worse".into(),
        Some(Verdict::Depends) => "depends".into(),
        Some(_) => "unsettled".into(),
    }
}

/// `wafertwin break-even`: how long an equipment type's repairs must take on
/// average for its PMs to pay. Runs the line with the PMs as given and with
/// their intervals times `pm_factor` (0: without them) on the same `seeds`
/// seeds, at longer or shorter repair times until the better line changes;
/// returns a JSON list, each with `types`, `mttr_h` (as given), `at`
/// ("factor", "above", "below" or "never"), `factor` (on the repair time;
/// None for "never"), `clear_between` (the factors tried up to which fewer
/// PMs, and from which the PMs, are clearly better) and `trials` (`factor`,
/// `gain` of fewer PMs in the objective's figure, `shipped`, `cycle_time_h`,
/// `ci95`, `given`, `fewer`). `types` defaults to all with failures and PMs;
/// `together` takes them as one. `progress` gets each trial's JSON with its
/// `types`, an exception there is raised after the runs. `cases` (name ->
/// JSON of equipment types by id) compares both lines in each case at its own
/// repair times: `cases` (trials, `case` = the name) and `verdict` on fewer
/// PMs over the repairs as given and all cases ("better", "worse", "depends":
/// clear both ways, "unsettled": not clear in all). The other keywords
/// are those of `run_options`.
#[pyfunction]
#[pyo3(signature = (spec, types=None, together=false, pm_factor=0.0, objective="cycle-time", seeds=5, max_factor=64.0,
                    min_factor=1.0/64.0, tolerance=0.1, progress=None, cases=None, **kwargs))]
#[allow(clippy::too_many_arguments)]
fn break_even(
    py: Python<'_>,
    spec: &str,
    types: Option<Vec<String>>,
    together: bool,
    pm_factor: f64,
    objective: &str,
    seeds: u32,
    max_factor: f64,
    min_factor: f64,
    tolerance: f64,
    progress: Option<Py<PyAny>>,
    cases: Option<&Bound<'_, pyo3::types::PyDict>>,
    kwargs: Option<&Bound<'_, pyo3::types::PyDict>>,
) -> PyResult<String> {
    use wafertwin_cli::BreakEvenAt;
    let cases = cases_of(cases)?;
    let opts = options_of(py, kwargs)?;
    let objective = objective.parse().map_err(|e: String| PyValueError::new_err(format!("objective: {e}")))?;
    let options = wafertwin_cli::BreakEvenOptions::default().with(|o| {
        o.types = types.unwrap_or_default();
        o.together = together;
        o.pm_factor = pm_factor;
        o.objective = objective;
        o.seeds = seeds;
        o.max_factor = max_factor;
        o.min_factor = min_factor;
        o.tolerance = tolerance;
        o.cases = cases;
    });
    let trial_js = |t: &wafertwin_cli::BreakEvenTrial| {
        json!({"factor": t.factor, "case": t.case, "gain": t.gain, "shipped": t.shipped, "cycle_time_h": t.cycle_time_h,
               "ci95": {"gain": t.gain_ci95, "shipped": t.shipped_ci95, "cycle_time_h": t.cycle_time_ci95},
               "given": runs_js(&t.given), "fewer": runs_js(&t.fewer)})
    };
    let mut failed: Option<PyErr> = None;
    let done = py.detach(|| {
        let mut report = |types: &[String], t: &wafertwin_cli::BreakEvenTrial| {
            let (Some(cb), None) = (progress.as_ref(), failed.as_ref()) else { return };
            let mut js = trial_js(t);
            js["types"] = json!(types);
            if let Err(e) = Python::attach(|py| cb.call1(py, (js.to_string(),)).map(drop)) {
                failed = Some(e);
            }
        };
        wafertwin_cli::break_even(Path::new(spec), &opts, &options, &mut report)
    });
    if let Some(e) = failed {
        return Err(e);
    }
    let found = done.map_err(|e| PyValueError::new_err(format!("break_even: {e}")))?;
    let found: Vec<Value> = found
        .iter()
        .map(|b| {
            let (at, factor) = match b.at {
                BreakEvenAt::Factor(f) => ("factor", Some(f)),
                BreakEvenAt::Above(f) => ("above", Some(f)),
                BreakEvenAt::Below(f) => ("below", Some(f)),
                _ => ("never", None),
            };
            let trials: Vec<Value> = b.trials.iter().map(trial_js).collect();
            let cases: Vec<Value> = b.cases.iter().map(trial_js).collect();
            json!({"types": b.types, "mttr_h": b.mttr_h, "at": at, "factor": factor,
                   "cases": cases, "verdict": verdict_js(b.verdict()),
                   "clear_between": b.clear_between(), "trials": trials})
        })
        .collect();
    Ok(Value::from(found).to_string())
}

/// `wafertwin improve`: what one tool more in each group of an equipment
/// type, or its setup times, mean repair time or PM durations times a
/// factor, gains, each type in turn, on the
/// same `seeds` seeds; returns JSON `{"baseline": {...}, "gains": [...]}`,
/// each gain with `type`, `lever` ("tool", "setups:F", "repairs:F", "failures:F", "scrap:F", "pm:F", "split:N:H", "merge:W:H", "cover:G"), `tools`,
/// `cycle_time_h` (as given minus with the lever, paired), `shipped` (with
/// minus as given) and their `ci95`, most cycle time first. `levers` ("tool",
/// "setups", "repairs", "pm", each with ":F", without 0.5) default to all
/// four at 0.5; "failures:F" multiplies the failure rate at every age (0: no
/// failures), "scrap:F" the type's `scrap_on_failure`; "split:N:H" does every PM in N parts, N times as often, each
/// H hours longer than its share (default 2 and 0), and "merge:W:H" lets the
/// due plans, and shorter ones within the share W of their interval of
/// falling due, join a tool's PM, each H hours shorter (default 0.2 and 0);
/// "cover:G" makes every PM include the work of the type's shorter ones, which
/// may run over their interval by the share G to wait for it (default 0)), `combos` ("TYPE=LEVER+TYPE=LEVER": pulled together, each
/// part alone too; `combos` in the JSON with `parts`, the gain, the sum of
/// the parts' `parts_cycle_time_h` and `interaction` = together minus
/// parts, paired; without `types` and `levers` only the parts run alone),
/// `greedy` (at most that many levers: those clear alone, most gain first,
/// each kept while it clearly adds to the set; `greedy` in the JSON with
/// `part`, `kept`, `cost`, `added` and the set's gain; of several factors of
/// one lever a type gets one, a deeper one in place of the shallower, which
/// `replaces` names, else null; `costs` {"LEVER" or
/// "TYPE=LEVER": cost} order it by gain per cost, `budget` caps the set's
/// cost, `greedy_cost` in the JSON; `tune` "workload" or "conwip" searches
/// the release limit on the line as given and with the set, the set's
/// against the given line's lots shipped without control less `max_loss`,
/// `tolerance` as `tune`'s; `tuned` in the JSON with `given`, `with_set`
/// (as `tune`'s result) and the paired `lead_time_saved`, `cycle_time_saved`),
/// `base` ("TYPE=LEVER+TYPE=LEVER": pulled first, the line as given is the
/// spec's with them), `objective` ("cycle_time", "shipped", "shipped_first" or "worth:W": what
/// gains are ranked and the set built by; each greedy step's `added` has
/// both; "worth:W" counts an hour as W lots, the sum in `worth` and
/// `ci95.worth` of a gain and in a step's `added.worth`, `worth_ci95`,
/// null with the others),
/// `confirm_seeds` (0 or at least 2: the kept levers stacked again on that
/// many seeds after `seeds`; `confirmed` in the JSON with `baseline`,
/// `steps` as `greedy`'s, `kept` when the lever clearly adds there too,
/// `cost` of those and `trimmed`, the set of those alone with `lost`, what
/// the others would add; null when that is all of them or none),
/// `budgets` (for each the best set it can pay of those the greedy builds
/// under any of them and `price_factors` kept on their way, `own_build` false
/// when its own build ended at a worse one; needs `costs`; `curve` in the JSON,
/// cheapest first, with `budget`, `set`, `cost`, `gain` against the line as
/// given and `more` against the budget before, `confirmed` the same on the
/// `confirm_seeds`),
/// `price_factors` (the budgets' sets again with one kind of lever's costs
/// times each; `prices` in the JSON with `kind`, `factor`, `curve`, and
/// `price_shares`, per budget the levers with the number of `cases`, prices
/// as given and changed, that buy them, and that by depth in `levers`),
/// `refine` (at most this many changes to the greedy set: levers that no
/// longer clearly add go, others are traded or added when clearly better;
/// `refined` in the JSON with `steps` (`removed`, `added`, `taken`, `cost`,
/// `gain`, its `more` against the set before the change), `set`, `cost`,
/// `gain` and `confirmed`, their `more` against the greedy set),
/// `refine_seeds` (a change that takes a lever out or cuts it less deep is
/// made only when the set is not clearly worse on this many seeds either,
/// more than `seeds`; the step's `checked`, else None),
/// `max_seeds` (a greedy step that `seeds` cannot decide gets as many more at
/// a time, up to this; its `runs` are those compared),
/// `rerank` (before each lever after the first kept, this many next in line
/// run on top of the set and the one that adds most is tried; 0: by the gains
/// alone),
/// `worths` (for each of these lots an hour is worth the best set within
/// `budget`, of those the builds for any of them kept, whatever `objective`;
/// `worths` in the JSON, least first, with `worth`, `set`, `cost`,
/// `own_build`, `gain`, its `more` against the set before, `value` in lots,
/// `level_at`, the worth at which the two are level, null when neither
/// trades lots for hours, `level_ci95`, its 95 % interval [low, high] (low 0:
/// the lots do not tell the sets apart; high null: the hours do not),
/// `level_settled`, whether both ends are there, and `confirmed` with its own
/// of these),
/// `worths_lead` (the hours of `worths` are lead time, from the planned
/// release; differs only under release control),
/// `types` to all; `progress` gets each gain's JSON as it ends, an exception
/// there is raised after the runs. The other keywords are those of
/// `run_options`.
#[pyfunction]
#[pyo3(signature = (spec, types=None, levers=None, seeds=3, progress=None, combos=None, greedy=0, costs=None, budget=None, tune=None, max_loss=0.01, tolerance=0.05, base=None, objective="cycle_time", confirm_seeds=0, budgets=None, price_factors=None, refine=0, refine_seeds=0, max_seeds=0, rerank=0, worths=None, worths_lead=false, **kwargs))]
#[allow(clippy::too_many_arguments)]
fn improve(
    py: Python<'_>,
    spec: &str,
    types: Option<Vec<String>>,
    levers: Option<Vec<String>>,
    seeds: u32,
    progress: Option<Py<PyAny>>,
    combos: Option<Vec<String>>,
    greedy: usize,
    costs: Option<std::collections::BTreeMap<String, f64>>,
    budget: Option<f64>,
    tune: Option<String>,
    max_loss: f64,
    tolerance: f64,
    base: Option<&str>,
    objective: &str,
    confirm_seeds: u32,
    budgets: Option<Vec<f64>>,
    price_factors: Option<Vec<f64>>,
    refine: usize,
    refine_seeds: u32,
    max_seeds: u32,
    rerank: usize,
    worths: Option<Vec<f64>>,
    worths_lead: bool,
    kwargs: Option<&Bound<'_, pyo3::types::PyDict>>,
) -> PyResult<String> {
    let opts = options_of(py, kwargs)?;
    let base = base
        .map(wafertwin_cli::parse_combo)
        .transpose()
        .map_err(|e| PyValueError::new_err(format!("base: {e}")))?
        .unwrap_or_default();
    let objective: wafertwin_cli::Objective =
        objective.parse().map_err(|e: String| PyValueError::new_err(format!("objective: {e}")))?;
    let levers: Vec<wafertwin_cli::Lever> = levers
        .unwrap_or_default()
        .iter()
        .map(|c| c.parse().map_err(|e: String| PyValueError::new_err(format!("levers: {e}"))))
        .collect::<PyResult<_>>()?;
    let options = wafertwin_cli::ImproveOptions::default().with(|o| {
        o.types = types.unwrap_or_default();
        o.levers = levers;
        o.seeds = seeds;
    });
    let combos: Vec<_> = combos
        .unwrap_or_default()
        .iter()
        .map(|c| wafertwin_cli::parse_combo(c).map_err(|e| PyValueError::new_err(format!("combos: {e}"))))
        .collect::<PyResult<_>>()?;
    let control = match tune.as_deref() {
        None => None,
        Some("workload") => Some(wafertwin_cli::Control::Workload),
        Some("conwip") => Some(wafertwin_cli::Control::Conwip),
        Some(other) => return Err(PyValueError::new_err(format!("tune: workload or conwip, not {other}"))),
    };
    let options = options.with(|o| {
        o.combos = combos;
        o.greedy = greedy;
        o.costs = costs.unwrap_or_default();
        o.budget = budget;
        o.base = base;
        o.objective = objective;
        o.confirm_seeds = confirm_seeds;
        o.budgets = budgets.unwrap_or_default();
        o.price_factors = price_factors.unwrap_or_default();
        o.refine = refine;
        o.refine_seeds = refine_seeds;
        o.max_seeds = max_seeds;
        o.rerank = rerank;
        o.worths = worths.unwrap_or_default();
        o.worths_lead = worths_lead;
        o.tune = control.map(|c| {
            wafertwin_cli::Tuning::default().with(|t| {
                t.control = c;
                t.max_loss = max_loss;
                t.tolerance = tolerance;
            })
        });
    });
    let gain_js = |g: &wafertwin_cli::Gain| {
        json!({"type": g.type_id, "lever": g.lever.name(), "tools": g.tools,
               "cycle_time_h": g.cycle_time_h, "shipped": g.shipped, "worth": g.worth,
               "ci95": {"cycle_time_h": g.cycle_time_ci95, "shipped": g.shipped_ci95, "worth": g.worth_ci95},
               "runs": runs_js(&g.runs)})
    };
    let mut failed: Option<PyErr> = None;
    let done = py.detach(|| {
        let mut report = |g: &wafertwin_cli::Gain| {
            let (Some(cb), None) = (progress.as_ref(), failed.as_ref()) else { return };
            let text = gain_js(g).to_string();
            if let Err(e) = Python::attach(|py| cb.call1(py, (text,)).map(drop)) {
                failed = Some(e);
            }
        };
        wafertwin_cli::improve_line(Path::new(spec), &opts, &options, &mut report)
    });
    if let Some(e) = failed {
        return Err(e);
    }
    let d = done.map_err(|e| PyValueError::new_err(format!("improve: {e}")))?;
    let gains: Vec<Value> = d.gains.iter().map(gain_js).collect();
    let combos: Vec<Value> = d
        .combos
        .iter()
        .map(|c| {
            json!({"parts": c.parts.iter().map(|(t, l)| json!([t, l.name()])).collect::<Vec<_>>(),
                   "cycle_time_h": c.cycle_time_h, "shipped": c.shipped,
                   "ci95": {"cycle_time_h": c.cycle_time_ci95, "shipped": c.shipped_ci95},
                   "parts_cycle_time_h": c.parts_cycle_time_h,
                   "interaction": {"cycle_time_h": c.interaction_h, "ci95": c.interaction_ci95},
                   "runs": runs_js(&c.runs)})
        })
        .collect();
    let step_js = |g: &wafertwin_cli::GreedyStep| {
        json!({"part": [g.part.0, g.part.1.name()], "kept": g.kept, "cost": g.cost,
               "replaces": g.replaces.map(wafertwin_cli::Lever::name),
               "added": {"cycle_time_h": g.added_h, "ci95": g.added_ci95,
                         "shipped": g.added_shipped, "shipped_ci95": g.added_shipped_ci95,
                         "worth": g.added_worth, "worth_ci95": g.added_worth_ci95},
               "cycle_time_h": g.cycle_time_h, "shipped": g.shipped,
               "ci95": {"cycle_time_h": g.cycle_time_ci95, "shipped": g.shipped_ci95},
               "runs": runs_js(&g.runs)})
    };
    let greedy: Vec<Value> = d.greedy.iter().map(step_js).collect();
    let confirmed = d.confirmed.as_ref().map(|c| {
        let trimmed = c.trimmed.as_ref().map(|t| {
            json!({"cycle_time_h": t.cycle_time_h, "shipped": t.shipped,
                   "ci95": {"cycle_time_h": t.cycle_time_ci95, "shipped": t.shipped_ci95},
                   "lost": {"cycle_time_h": t.lost_h, "ci95": t.lost_ci95,
                            "shipped": t.lost_shipped, "shipped_ci95": t.lost_shipped_ci95},
                   "runs": runs_js(&t.runs)})
        });
        json!({"baseline": runs_js(&c.baseline), "steps": c.steps.iter().map(step_js).collect::<Vec<_>>(),
               "cost": c.cost(), "trimmed": trimmed})
    });
    let part_js = |p: &(String, wafertwin_cli::Lever)| json!([p.0, p.1.name()]);
    let refined = d.refined.as_ref().map(|r| {
        let steps: Vec<Value> = r
            .steps
            .iter()
            .map(|x| {
                json!({"removed": x.removed.as_ref().map(part_js), "added": x.added.as_ref().map(part_js),
                       "taken": x.taken, "cost": x.cost, "gain": set_js(&x.gain),
                       "checked": x.checked.as_ref().map(set_js)})
            })
            .collect();
        json!({"steps": steps, "set": r.set.iter().map(part_js).collect::<Vec<_>>(), "cost": r.cost,
               "gain": set_js(&r.gain), "confirmed": r.confirmed.as_ref().map(set_js)})
    });
    let point_js = |p: &wafertwin_cli::BudgetPoint| {
        json!({"budget": p.budget, "cost": p.cost, "own_build": p.own_build,
               "set": p.set.iter().map(|(t, l)| json!([t, l.name()])).collect::<Vec<_>>(),
               "gain": set_js(&p.gain), "confirmed": p.confirmed.as_ref().map(set_js)})
    };
    let curve: Vec<Value> = d.curve.iter().map(point_js).collect();
    let worths: Vec<Value> = d
        .worths
        .iter()
        .map(|p| {
            json!({"worth": p.worth, "cost": p.cost, "own_build": p.own_build,
                   "set": p.set.iter().map(part_js).collect::<Vec<_>>(),
                   "gain": worth_js(&p.gain, p.value),
                   "confirmed": p.confirmed.as_ref().map(|g| worth_js(g, p.confirmed_value))})
        })
        .collect();
    let prices: Vec<Value> = d
        .prices
        .iter()
        .map(|p| {
            json!({"kind": p.kind, "factor": p.factor,
                   "curve": p.curve.iter().map(point_js).collect::<Vec<_>>()})
        })
        .collect();
    let shares: Vec<Value> = if d.prices.is_empty() { &[][..] } else { &d.curve[..] }
        .iter()
        .enumerate()
        .map(|(i, b)| {
            let levers: Vec<Value> = d
                .price_shares(i)
                .iter()
                .map(|s| {
                    json!({"type": s.type_id, "kind": s.kind, "cases": s.cases,
                           "levers": s.levers.iter().map(|(l, n)| json!([l.name(), n])).collect::<Vec<_>>()})
                })
                .collect();
            json!({"budget": b.budget, "levers": levers})
        })
        .collect();
    let saved = |x: Option<(f64, Option<f64>)>| json!({"h": x.map(|c| c.0), "ci95": x.and_then(|c| c.1)});
    let tuned = d.tuned.as_ref().map(|t| {
        json!({"given": tuned_js(&t.given), "with_set": tuned_js(&t.with_set),
               "lead_time_saved": saved(t.lead_time_saved()), "cycle_time_saved": saved(t.cycle_time_saved())})
    });
    Ok(json!({"baseline": {"shipped": d.shipped(), "cycle_time_h": d.cycle_time_h(), "runs": runs_js(&d.baseline)},
              "gains": gains, "combos": combos, "greedy": greedy,
              "greedy_cost": d.greedy_cost(), "confirmed": confirmed, "refined": refined, "curve": curve, "worths": worths,
              "prices": prices, "price_shares": shares, "tuned": tuned})
    .to_string())
}

/// A `keep_up` / `load_curve` trial as JSON.
fn rate_trial_js(t: &wafertwin_cli::RateTrial) -> Value {
    let runs: Vec<Value> = t
        .runs
        .iter()
        .map(|r| {
            json!({"seed": r.seed, "released": r.released, "shipped": r.shipped, "scrapped": r.scrapped, "major_failures": r.major_failures,
                       "shipped_total": r.shipped_total, "wip_from": r.wip_from, "wip_end": r.wip_end,
                       "cycle_time_h": r.cycle_time_h, "failures": r.failures, "pm_h": r.pm_h, "down_h": r.down_h})
        })
        .collect();
    json!({"factor": t.factor, "ratio": t.ratio, "ci95": t.ci95, "keeps_up": t.keeps_up, "clear": t.clear, "released": t.released(),
               "shipped": t.shipped(), "wip_growth": t.wip_growth(), "cycle_time_h": t.cycle_time_h(),
               "shipped_total": t.shipped_total(), "failures": t.failures(),
               "major_failures": t.major_failures(), "scrapped": t.scrapped(), "pm_h": t.pm_h(),
               "down_h": t.down_h(), "runs": runs})
}

/// `wafertwin load-curve` (`wafertwin_cli::load_curve`): the line as given
/// and each of `lines` (name -> "TYPE=LEVER+TYPE=LEVER") at every factor on
/// the wafer starts, on the same seeds. Returns JSON `{"from_h", "lines"}`,
/// each line with `name` ("as given" first) and `points`, one per factor: a
/// trial as `keep_up`'s plus `added_shipped`, `saved_cycle_time_h`,
/// `saved_wip`, `added_scrapped`, `added_failures`, `saved_pm_h` and `saved_down_h` against the line as given (`[mean, 95 % half-width]`, paired
/// by seed; None for that line itself). `base` pulls levers on every line;
/// `progress` gets each line's JSON as it ends, an exception there is raised
/// at the end. `cases` (name -> JSON of equipment types by id) repeats it all
/// with those types: `cases` (the lines again, `case` = the name) and, per
/// point of `lines` (None for the first), `verdict` `{"shipped", "cycle_time_h"}`
/// ("better", "worse", "depends": clear both ways, "unsettled": not clear in
/// all). The other keywords are those of `run_options`.
#[pyfunction]
#[pyo3(signature = (spec, lines=None, factors=None, seeds=3, from_h=None, slack=0.005, base=None, progress=None, cases=None, **kwargs))]
#[allow(clippy::too_many_arguments)]
fn load_curve(
    py: Python<'_>,
    spec: &str,
    lines: Option<&Bound<'_, pyo3::types::PyDict>>,
    factors: Option<Vec<f64>>,
    seeds: u32,
    from_h: Option<f64>,
    slack: f64,
    base: Option<&str>,
    progress: Option<Py<PyAny>>,
    cases: Option<&Bound<'_, pyo3::types::PyDict>>,
    kwargs: Option<&Bound<'_, pyo3::types::PyDict>>,
) -> PyResult<String> {
    let opts = options_of(py, kwargs)?;
    let cases = cases_of(cases)?;
    let levers = |what: &str, text: &str| {
        wafertwin_cli::parse_combo(text).map_err(|e| PyValueError::new_err(format!("{what}: {e}")))
    };
    let mut curve = wafertwin_cli::LoadCurve::default().with(|c| {
        c.seeds = seeds;
        c.from_h = from_h;
        c.slack = slack;
        c.cases = cases;
    });
    if let Some(f) = factors {
        curve.factors = f;
    }
    if let Some(b) = base {
        curve.base = levers("base", b)?;
    }
    if let Some(d) = lines {
        for (name, text) in d.iter() {
            let (name, text): (String, String) = (name.extract()?, text.extract()?);
            let pulled = levers(&name, &text)?;
            curve.lines.push((name, pulled));
        }
    }
    let line_js = |l: &wafertwin_cli::LoadLine| {
        let points: Vec<Value> = l
            .points
            .iter()
            .map(|p| {
                let mut v = rate_trial_js(&p.trial);
                v["added_shipped"] = json!(p.added_shipped);
                v["saved_cycle_time_h"] = json!(p.saved_cycle_time_h);
                v["saved_wip"] = json!(p.saved_wip);
                v["added_scrapped"] = json!(p.added_scrapped);
                v["added_failures"] = json!(p.added_failures);
                v["saved_pm_h"] = json!(p.saved_pm_h);
                v["saved_down_h"] = json!(p.saved_down_h);
                v
            })
            .collect();
        json!({"name": l.name, "case": l.case, "points": points})
    };
    let mut failed: Option<PyErr> = None;
    let done = py.detach(|| {
        let mut report = |l: &wafertwin_cli::LoadLine| {
            let (Some(cb), None) = (progress.as_ref(), failed.as_ref()) else { return };
            let text = line_js(l).to_string();
            if let Err(e) = Python::attach(|py| cb.call1(py, (text,)).map(drop)) {
                failed = Some(e);
            }
        };
        wafertwin_cli::load_curve(Path::new(spec), &opts, &curve, &mut report)
    });
    if let Some(e) = failed {
        return Err(e);
    }
    let r = done.map_err(|e| PyValueError::new_err(format!("load_curve: {e}")))?;
    let mut lines: Vec<Value> = r.lines.iter().map(line_js).collect();
    for (k, line) in lines.iter_mut().enumerate().filter(|_| !r.cases.is_empty()) {
        for (i, p) in line["points"].as_array_mut().into_iter().flatten().enumerate() {
            p["verdict"] = json!({"shipped": verdict_js(r.verdict(k, i, |p| p.added_shipped)),
                                  "cycle_time_h": verdict_js(r.verdict(k, i, |p| p.saved_cycle_time_h))});
        }
    }
    let cases: Vec<Value> = r.cases.iter().map(line_js).collect();
    Ok(json!({"from_h": r.from_h, "lines": lines, "cases": cases}).to_string())
}

/// The groups of a line whose tools do their PMs at the same time
/// (`wafertwin_cli::line_pm_overlaps`), from one run: to ask before a search
/// (`tune_pm`, `improve`, ..), which the command line does by itself. Returns a
/// JSON array as `pm_overlaps` does, of the clustered ones only. `base`
/// ("TYPE=LEVER+TYPE=LEVER") pulls levers first, as in the search. The other
/// keywords are those of `run_options`.
#[pyfunction]
#[pyo3(signature = (spec, base=None, **kwargs))]
fn line_pm_overlaps(
    py: Python<'_>,
    spec: &str,
    base: Option<&str>,
    kwargs: Option<&Bound<'_, pyo3::types::PyDict>>,
) -> PyResult<String> {
    let base = base
        .map(wafertwin_cli::parse_combo)
        .transpose()
        .map_err(|e| PyValueError::new_err(format!("base: {e}")))?
        .unwrap_or_default();
    let opts = options_of(py, kwargs)?;
    let found = py
        .detach(|| wafertwin_cli::line_pm_overlaps(Path::new(spec), &opts, &base))
        .map_err(|e| PyValueError::new_err(format!("line_pm_overlaps: {e}")))?;
    Ok(to_json(&found.iter().map(overlap_js).collect::<Vec<_>>()))
}

/// `wafertwin keep-up` (`wafertwin_cli::keep_up`): the largest factor on
/// every product's wafer starts the line keeps up with: from `max_factor`
/// down by `step`, then bisected to `tolerance`; a factor keeps up when the
/// lots shipped from `from_h` (None: half the horizon) to the horizon are at
/// least `1 - slack` of those released then (means over `seeds`; with
/// `max_seeds`, `seeds` more while the 95 % interval holds `1 - slack`). `base` ("TYPE=LEVER+TYPE=LEVER") pulls levers first. Returns
/// JSON `{"from_h", "factor" (None: none down to `min_factor`),
/// "clearly_kept", "clearly_over" (the largest / smallest factor tried whose
/// interval is clear, or None), "trials", "confirmed" (the factor found and
/// the clearly kept one on `confirm_seeds` later seeds, as trials),
/// "confirmed_kept" (the largest of them clearly kept, or None)}`, each trial with `factor`,
/// `ratio`, `ci95` (half-width; None with one seed), `keeps_up`, `clear`, the window's `released`,
/// `shipped`, `wip_growth`, `cycle_time_h`, `scrapped`, `failures`, `major_failures`, `pm_h` and `down_h`
/// (tool-hours in PMs and under repair), `shipped_total` and its `runs`;
/// `progress` gets each trial's JSON as it ends, an exception there is
/// raised after the search. The other keywords are those of `run_options`.
#[pyfunction]
#[pyo3(signature = (spec, seeds=3, from_h=None, slack=0.005, step=0.05, tolerance=0.01, max_factor=1.0, min_factor=0.5, base=None, progress=None, max_seeds=0, confirm_seeds=0, **kwargs))]
#[allow(clippy::too_many_arguments)]
fn keep_up(
    py: Python<'_>,
    spec: &str,
    seeds: u32,
    from_h: Option<f64>,
    slack: f64,
    step: f64,
    tolerance: f64,
    max_factor: f64,
    min_factor: f64,
    base: Option<&str>,
    progress: Option<Py<PyAny>>,
    max_seeds: u32,
    confirm_seeds: u32,
    kwargs: Option<&Bound<'_, pyo3::types::PyDict>>,
) -> PyResult<String> {
    let opts = options_of(py, kwargs)?;
    let base = base
        .map(wafertwin_cli::parse_combo)
        .transpose()
        .map_err(|e| PyValueError::new_err(format!("base: {e}")))?
        .unwrap_or_default();
    let search = wafertwin_cli::KeepUp::default().with(|k| {
        k.seeds = seeds;
        k.max_seeds = max_seeds;
        k.confirm_seeds = confirm_seeds;
        k.from_h = from_h;
        k.slack = slack;
        k.step = step;
        k.tolerance = tolerance;
        k.max_factor = max_factor;
        k.min_factor = min_factor;
        k.base = base;
    });
    let mut failed: Option<PyErr> = None;
    let done = py.detach(|| {
        let mut report = |t: &wafertwin_cli::RateTrial| {
            let (Some(cb), None) = (progress.as_ref(), failed.as_ref()) else { return };
            let text = rate_trial_js(t).to_string();
            if let Err(e) = Python::attach(|py| cb.call1(py, (text,)).map(drop)) {
                failed = Some(e);
            }
        };
        wafertwin_cli::keep_up(Path::new(spec), &opts, &search, &mut report)
    });
    if let Some(e) = failed {
        return Err(e);
    }
    let k = done.map_err(|e| PyValueError::new_err(format!("keep_up: {e}")))?;
    let trials: Vec<Value> = k.trials.iter().map(rate_trial_js).collect();
    let confirmed: Vec<Value> = k.confirmed.iter().map(rate_trial_js).collect();
    Ok(json!({"from_h": k.from_h, "factor": k.factor, "clearly_kept": k.clearly_kept(),
              "clearly_over": k.clearly_over(), "trials": trials,
              "confirmed": confirmed, "confirmed_kept": k.confirmed_kept()})
    .to_string())
}

/// Runs by seed, as JSON.
fn runs_js(runs: &[wafertwin_cli::Run]) -> Vec<Value> {
    runs.iter().map(|r| json!({"seed": r.seed, "shipped": r.shipped, "cycle_time_h": r.cycle_time_h})).collect()
}

/// What a set gains, as JSON.
fn set_js(g: &wafertwin_cli::SetGain) -> Value {
    json!({"cycle_time_h": g.cycle_time_h, "lead_time_h": g.lead_time_h, "shipped": g.shipped,
           "ci95": {"cycle_time_h": g.cycle_time_ci95, "lead_time_h": g.lead_time_ci95, "shipped": g.shipped_ci95},
           "more": {"cycle_time_h": g.more_h, "ci95": g.more_ci95,
                    "lead_time_h": g.more_lead_h, "lead_time_ci95": g.more_lead_ci95,
                    "shipped": g.more_shipped, "shipped_ci95": g.more_shipped_ci95},
           "runs": runs_js(&g.runs)})
}

/// That with its value in lots and where it is level with the set before.
fn worth_js(g: &wafertwin_cli::SetGain, value: Option<(f64, Option<f64>)>) -> Value {
    let mut v = set_js(g);
    v["value"] = json!({"lots": value.map(|c| c.0), "ci95": value.and_then(|c| c.1)});
    v["level_at"] = json!(g.level);
    v["level_ci95"] = json!(g.level_ci95);
    v["level_settled"] = json!(g.level_settled());
    v
}

/// `wafertwin tune-joint`: searches PM intervals and the release-control
/// limit in turn against one output target (`1 - max_loss` of the spec's
/// PMs without control) and returns the baseline, the target, the rounds
/// (`limit_before`, `pm` as `tune_pm` gives it or None, `release` as `tune`),
/// the tuned equipment types, the limit and the best trial as JSON. The
/// arguments are those of `tune` and `tune_pm` (`seeds` and `max_seeds` for
/// both), `rounds`, `confirm_seeds` (`confirmed`: baseline, limit_alone,
/// best on later seeds), `baseline_seeds` (at least the most a trial may get) and `from_plan` (each round's PM search starts from fitted
/// plans, as `tune_pm`'s), `campaigns` (the setup campaigns instead of the
/// PMs, as `tune_pm`'s), `objective` (of the PM search, as `tune_pm`'s;
/// all but "cycle_time" also raise the target to what the PMs found ship),
/// `worths` (for each of these lots an hour is worth, the PMs and the limit
/// worth most, `max_loss` aside; `worths` in the JSON, least first, with
/// `worth`, `equipment` (the types that differ), `limit`, `gain` and
/// `confirmed` as `improve`'s),
/// `worths_lead` (the hours are lead time, from the planned release),
/// `max_stretch` (as `tune_pm`'s, from the spec's intervals over all rounds);
/// `progress` gets `[stage, round, trial JSON]` with
/// stage "baseline" (round None), "pm" or "release", or "worth_pm" or
/// "worth_release" with the worth for the round. The other keywords are
/// those of `run_options` (not `conwip` or `bottleneck_h`).
#[pyfunction]
#[pyo3(signature = (spec, control="workload", types=None, factors=None, max_loss=0.01, seeds=1, max_seeds=0,
                    min_gain=0.0, tolerance=0.05, rounds=2, progress=None, confirm_seeds=0,
                    baseline_seeds=0, from_plan=false, campaigns=false, objective="cycle_time", worths=None, worths_lead=false, max_stretch=None, plan_group=false, **kwargs))]
#[allow(clippy::too_many_arguments)]
fn tune_joint(
    py: Python<'_>,
    spec: &str,
    control: &str,
    types: Option<Vec<String>>,
    factors: Option<Vec<f64>>,
    max_loss: f64,
    seeds: u32,
    max_seeds: u32,
    min_gain: f64,
    tolerance: f64,
    rounds: u32,
    progress: Option<Py<PyAny>>,
    confirm_seeds: u32,
    baseline_seeds: u32,
    from_plan: bool,
    campaigns: bool,
    objective: &str,
    worths: Option<Vec<f64>>,
    worths_lead: bool,
    max_stretch: Option<f64>,
    plan_group: bool,
    kwargs: Option<&Bound<'_, pyo3::types::PyDict>>,
) -> PyResult<String> {
    let opts = options_of(py, kwargs)?;
    let objective: wafertwin_cli::Objective =
        objective.parse().map_err(|e: String| PyValueError::new_err(format!("objective: {e}")))?;
    if opts.conwip.is_some() || opts.bottleneck_h.is_some() {
        return Err(PyValueError::new_err("tune_joint sets the limit itself: leave out conwip and bottleneck_h"));
    }
    let control = match control {
        "workload" => wafertwin_cli::Control::Workload,
        "conwip" => wafertwin_cli::Control::Conwip,
        other => return Err(PyValueError::new_err(format!("control: {other:?} is not workload or conwip"))),
    };
    let tuning = wafertwin_cli::JointTuning::default().with(|t| {
        t.pm.types = types.unwrap_or_default();
        if let Some(f) = factors {
            t.pm.factors = f;
        }
        t.pm.seeds = seeds;
        t.pm.max_seeds = max_seeds;
        t.pm.min_gain = min_gain;
        t.pm.from_plan = from_plan;
        t.pm.plan_group = plan_group;
        t.pm.objective = objective;
        t.pm.max_stretch = max_stretch;
        if campaigns {
            t.pm.knob = wafertwin_cli::Knob::Campaigns;
        }
        t.release.control = control;
        t.release.max_loss = max_loss;
        t.release.tolerance = tolerance;
        t.release.seeds = seeds;
        t.release.max_seeds = max_seeds;
        t.rounds = rounds;
        t.confirm_seeds = confirm_seeds;
        t.baseline_seeds = baseline_seeds;
        t.worths = worths.unwrap_or_default();
        t.worths_lead = worths_lead;
    });
    let mut failed: Option<PyErr> = None;
    let tuned = py.detach(|| {
        let mut report = |t: wafertwin_cli::JointTrial<'_>| {
            let (Some(cb), None) = (progress.as_ref(), failed.as_ref()) else { return };
            let text = match t {
                wafertwin_cli::JointTrial::Baseline(t) => json!(["baseline", null, trial_js(t)]),
                wafertwin_cli::JointTrial::Pm(r, t) => json!(["pm", r, pm_trial_js(t)]),
                wafertwin_cli::JointTrial::Release(r, t) => json!(["release", r, trial_js(t)]),
                wafertwin_cli::JointTrial::WorthPm(w, t) => json!(["worth_pm", w, pm_trial_js(t)]),
                wafertwin_cli::JointTrial::WorthRelease(w, t) => json!(["worth_release", w, trial_js(t)]),
                _ => return,
            }
            .to_string();
            Python::attach(|py| {
                if let Err(e) = cb.call1(py, (text,)) {
                    failed = Some(e);
                }
            });
        };
        wafertwin_cli::tune_joint(Path::new(spec), &opts, &tuning, &mut report)
    });
    if let Some(e) = failed {
        return Err(e);
    }
    let tuned = tuned.map_err(|e| PyValueError::new_err(format!("tune_joint: {e}")))?;
    let rounds: Vec<Value> = tuned
        .rounds
        .iter()
        .map(|r| {
            let pm = r.pm.as_ref().map(|p| {
                json!({"trials": p.trials.iter().map(pm_trial_js).collect::<Vec<_>>(),
                       "best": pm_trial_js(&p.best), "equipment": p.equipment})
            });
            let release = json!({
                "trials": r.release.trials.iter().map(trial_js).collect::<Vec<_>>(),
                "tightest": r.release.tightest.as_ref().map(trial_js),
                "best": trial_js(&r.release.best),
            });
            json!({"limit_before": r.limit_before, "pm": pm, "release": release})
        })
        .collect();
    let confirmed = tuned.confirmed.as_ref().map(|c| {
        json!({"baseline": trial_js(&c.baseline), "limit_alone": trial_js(&c.limit_alone), "best": trial_js(&c.best)})
    });
    let worths: Vec<Value> = tuned
        .worths
        .iter()
        .map(|p| {
            json!({"worth": p.worth, "equipment": p.equipment, "limit": p.limit,
                   "gain": worth_js(&p.gain, p.value),
                   "confirmed": p.confirmed.as_ref()
                       .map(|g| worth_js(g, p.confirmed_value))})
        })
        .collect();
    Ok(json!({"baseline": trial_js(&tuned.baseline), "target_shipped": tuned.target_shipped, "rounds": rounds,
              "equipment": tuned.equipment, "limit": tuned.limit, "best": trial_js(&tuned.best),
              "confirmed": confirmed, "worths": worths})
    .to_string())
}

/// The Rust crates of wafertwin (stage 8a of ADR 0004: low-level, JSON in and out).
#[pymodule]
#[pyo3(name = "_engine")]
fn engine(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add("SCHEMA_VERSION", wafertwin_core::SCHEMA_VERSION)?;
    m.add("__version__", env!("CARGO_PKG_VERSION"))?;
    m.add_function(wrap_pyfunction!(load, m)?)?;
    m.add_function(wrap_pyfunction!(read_smt2020, m)?)?;
    m.add_function(wrap_pyfunction!(synthetic_fab, m)?)?;
    m.add_function(wrap_pyfunction!(group_flows, m)?)?;
    m.add_function(wrap_pyfunction!(flow_distance_m, m)?)?;
    m.add_function(wrap_pyfunction!(plan, m)?)?;
    m.add_function(wrap_pyfunction!(add_stocker, m)?)?;
    m.add_function(wrap_pyfunction!(add_lane_stockers, m)?)?;
    m.add_function(wrap_pyfunction!(add_intrabay, m)?)?;
    m.add_function(wrap_pyfunction!(rail_graph, m)?)?;
    m.add_function(wrap_pyfunction!(recipe_time_issues, m)?)?;
    m.add_function(wrap_pyfunction!(generate_layout, m)?)?;
    m.add_function(wrap_pyfunction!(build_loop, m)?)?;
    m.add_function(wrap_pyfunction!(shortest_path_m, m)?)?;
    m.add_function(wrap_pyfunction!(travel_time_min, m)?)?;
    m.add_function(wrap_pyfunction!(sensors_for, m)?)?;
    m.add_function(wrap_pyfunction!(templates, m)?)?;
    m.add_function(wrap_pyfunction!(simulate, m)?)?;
    m.add_function(wrap_pyfunction!(simulate_events, m)?)?;
    m.add_function(wrap_pyfunction!(write_sensors_parquet, m)?)?;
    m.add_class::<Events>()?;
    m.add_class::<QueueEntry>()?;
    m.add_function(wrap_pyfunction!(write_sensors_csv, m)?)?;
    m.add_function(wrap_pyfunction!(readings, m)?)?;
    m.add_function(wrap_pyfunction!(sensor_catalog, m)?)?;
    m.add_function(wrap_pyfunction!(alarm_stats, m)?)?;
    m.add_function(wrap_pyfunction!(tune_pm, m)?)?;
    m.add_function(wrap_pyfunction!(downtime, m)?)?;
    m.add_function(wrap_pyfunction!(break_even, m)?)?;
    m.add_function(wrap_pyfunction!(improve, m)?)?;
    m.add_function(wrap_pyfunction!(keep_up, m)?)?;
    m.add_function(wrap_pyfunction!(load_curve, m)?)?;
    m.add_function(wrap_pyfunction!(tune_joint, m)?)?;
    m.add_function(wrap_pyfunction!(drift_apc_shares, m)?)?;
    m.add_function(wrap_pyfunction!(kpis, m)?)?;
    m.add_function(wrap_pyfunction!(fit_failures, m)?)?;
    m.add_function(wrap_pyfunction!(combined_start_p, m)?)?;
    m.add_function(wrap_pyfunction!(plan_pm, m)?)?;
    m.add_function(wrap_pyfunction!(apply_fit, m)?)?;
    m.add_function(wrap_pyfunction!(down_times, m)?)?;
    m.add_function(wrap_pyfunction!(silent_tools, m)?)?;
    m.add_function(wrap_pyfunction!(pm_overlaps, m)?)?;
    m.add_function(wrap_pyfunction!(line_pm_overlaps, m)?)?;
    m.add_function(wrap_pyfunction!(frequent_failers, m)?)?;
    m.add_function(wrap_pyfunction!(select_failure_models, m)?)?;
    m.add_function(wrap_pyfunction!(due_allowances, m)?)?;
    m.add_function(wrap_pyfunction!(usda, m)?)?;
    m.add_function(wrap_pyfunction!(scene, m)?)?;
    m.add_function(wrap_pyfunction!(run, m)?)?;
    m.add_function(wrap_pyfunction!(run_options, m)?)?;
    m.add_function(wrap_pyfunction!(tune, m)?)?;
    m.add_class::<RunOptions>()?;
    Ok(())
}
