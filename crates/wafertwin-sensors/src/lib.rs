//! wafertwin-sensors: sensor data designed into each equipment type.
//!
//! Sensors are part of the equipment design (`EquipmentType::sensor_template`
//! and `EquipmentType::sensors`). Their readings are synthesised from any
//! [`SimEvent`] stream, so they follow what each tool was doing (ADR 0002):
//!
//! ```text
//! target = recipe-phase setpoint while processing, else level[state]
//!        + precursor drift in the degradation window before a failure
//! value  = gain * first_order(target) + offset + noise
//! ```
//!
//! - **Recipes**: each step names a recipe; its phases are scaled to the
//!   step's process time and set sensor targets. Time spent DOWN during a step
//!   does not advance the recipe.
//! - **Tool-to-tool variation**: every tool gets its own gain and offset per
//!   sensor (`tool_gain_std`, `tool_offset_std`), reproducible per seed.
//! - **Setting history**: [`ToolSetting`] entries add offsets and gains from a
//!   given hour on.
//! - **Averted failures** (ADR 0007): a `predictive_maintenance` event ends
//!   the precursor drift of the failure it averted; `minutes_to_failure`
//!   still counts to that failure until the maintenance.
//! - **Dynamics**: `time_constant_min` gives a first-order response.
//! - **Alarms**: while a recipe sets a sensor, limits follow the setpoint;
//!   otherwise the sensor's absolute limits apply. Edge-triggered, and not
//!   checked for [`SETTLE_TAUS`] time constants after a target change.
//! - **Labels**: `minutes_to_failure` for remaining-useful-life models, and
//!   `target` (the nominal value) so residuals can be computed.
//!
//! Port of the Python reference `wafertwin.sensors`; outputs are identical
//! (CSV bytes, alarms, catalog), checked by `tests/parity.rs`.

pub mod templates;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::{self, BufWriter, Write};
use std::path::Path;

use serde::Serialize;
use wafertwin_core::{
    EquipmentType, EventKind, Layout, Name, Recipe, RecipePhase, Route, SensorFault, SensorFaultKind, SensorReading,
    SensorSpec, SimEvent, Source, Step, ToolGroup, ToolSetting,
};
use wafertwin_equipment::{PyRandom, tool_rng};
use wafertwin_numeric::{math, py_repr, py_round, py_sum};

/// Alarms are not checked until a sensor has settled for this many time constants after a target change.
pub const SETTLE_TAUS: f64 = 3.0;

/// Columns of [`write_csv`], in order.
pub const CSV_FIELDS: [&str; 10] =
    ["t", "tool_id", "sensor_id", "value", "state", "recipe_id", "phase", "target", "minutes_to_failure", "source"];

/// [`CSV_FIELDS`] plus `sensor_fault`, the header when any sensor has a `fault` model.
pub const CSV_FIELDS_WITH_FAULT: [&str; 11] = [
    "t",
    "tool_id",
    "sensor_id",
    "value",
    "state",
    "recipe_id",
    "phase",
    "target",
    "minutes_to_failure",
    "source",
    "sensor_fault",
];

/// Whether any of the tools' sensors has a `fault` model (the CSV then has a `sensor_fault` column).
pub fn has_sensor_faults(tools: &BTreeMap<String, &EquipmentType>) -> Result<bool, SensorError> {
    for eq in tools.values() {
        if sensors_for(Some(eq))?.iter().any(|s| s.fault.is_some()) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Errors of sensor synthesis.
#[derive(Debug, thiserror::Error)]
pub enum SensorError {
    /// An equipment type names a template that does not exist.
    #[error("{equipment}: unknown sensor_template {template:?}; have {:?}", templates::NAMES)]
    UnknownTemplate {
        /// Equipment type id.
        equipment: String,
        /// The unknown template name.
        template: String,
    },
    /// An equipment type's drift names a sensor it does not have, or one with an ageing of its own.
    #[error("{equipment}: drift sensor {sensor:?} {reason}")]
    DriftSensor {
        /// Equipment type id.
        equipment: String,
        /// The sensor the drift names.
        sensor: String,
        /// What is wrong with it.
        reason: &'static str,
    },
    /// The sampling period is not positive.
    #[error("period_min must be positive, got {0}")]
    Period(f64),
    /// Writing the CSV failed.
    #[error(transparent)]
    Io(#[from] io::Error),
}

/// Everything beyond the events that shapes the readings.
#[derive(Debug, Clone, Default)]
pub struct Context {
    /// Steps by id (they name the recipe).
    pub steps: BTreeMap<String, Step>,
    /// Recipes by id.
    pub recipes: BTreeMap<String, Recipe>,
    /// Setting history of the physical tools.
    pub settings: Vec<ToolSetting>,
}

impl Context {
    /// Steps of all routes by id; a later route's step replaces an earlier one with the same id
    /// (Python's `FabInputs.steps`).
    pub fn new<'a>(
        routes: impl IntoIterator<Item = &'a Route>,
        recipes: BTreeMap<String, Recipe>,
        settings: Vec<ToolSetting>,
    ) -> Self {
        let steps = routes.into_iter().flat_map(|r| &r.steps).map(|s| (s.id.clone(), s.clone())).collect();
        Self { steps, recipes, settings }
    }
}

/// Which samples to produce.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct Sampling {
    /// Sampling period, unless a sensor sets its own `period_min`.
    pub period_min: f64,
    /// Seed of the tool variation and noise streams.
    pub seed: u64,
    /// First sample time (labels still see all failures).
    pub start_min: f64,
    /// Last sample time; the end of the events when `None`.
    pub end_min: Option<f64>,
}

impl Sampling {
    /// Returns the value after `f` changed it (the type is `#[non_exhaustive]`).
    #[must_use]
    pub fn with(mut self, f: impl FnOnce(&mut Self)) -> Self {
        f(&mut self);
        self
    }
}

impl Default for Sampling {
    fn default() -> Self {
        Self { period_min: 5.0, seed: 0, start_min: 0.0, end_min: None }
    }
}

/// One reading, borrowing its strings from the inputs.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Reading<'a> {
    /// Sample time (min), rounded to 3 decimals.
    pub t: f64,
    /// Tool id.
    pub tool_id: &'a str,
    /// Sensor id.
    pub sensor_id: &'a str,
    /// Measured value, rounded to 6 decimals.
    pub value: f64,
    /// Tool state at `t`.
    pub state: &'a str,
    /// Recipe being run, if any.
    pub recipe_id: Option<&'a str>,
    /// Recipe phase, if any.
    pub phase: Option<&'a str>,
    /// Nominal value (before drift, dynamics, variation and noise).
    pub target: f64,
    /// Minutes to the tool's next failure.
    pub minutes_to_failure: Option<f64>,
    /// Kind of the sensor fault under way, if any.
    pub sensor_fault: Option<SensorFaultKind>,
}

impl Reading<'_> {
    /// The reading as the canonical schema type.
    pub fn to_reading(&self) -> SensorReading {
        {
            let mut v = SensorReading::default();
            v.t = self.t;
            v.tool_id = self.tool_id.into();
            v.sensor_id = self.sensor_id.into();
            v.value = self.value;
            v.state = self.state.into();
            v.recipe_id = self.recipe_id.map(Into::into);
            v.phase = self.phase.map(Into::into);
            v.target = Some(self.target);
            v.minutes_to_failure = self.minutes_to_failure;
            v.sensor_fault = self.sensor_fault;
            v.source = Source::Sim;
            v
        }
    }

    /// The reading as one CSV line with the `sensor_fault` column last
    /// ([`CSV_FIELDS_WITH_FAULT`]).
    pub fn write_csv_line_with_fault(&self, w: &mut impl Write) -> io::Result<()> {
        let opt = |x: Option<f64>| x.map(py_repr).unwrap_or_default();
        writeln_crlf(
            w,
            &[
                &py_repr(self.t),
                self.tool_id,
                self.sensor_id,
                &py_repr(self.value),
                self.state,
                self.recipe_id.unwrap_or(""),
                self.phase.unwrap_or(""),
                &py_repr(self.target),
                &opt(self.minutes_to_failure),
                "sim",
                self.sensor_fault.map_or("", SensorFaultKind::as_str),
            ],
        )
    }

    /// The reading as one CSV line (with `\r\n`), as Python's `csv.DictWriter` writes it.
    pub fn write_csv_line(&self, w: &mut impl Write) -> io::Result<()> {
        let opt = |x: Option<f64>| x.map(py_repr).unwrap_or_default();
        writeln_crlf(
            w,
            &[
                &py_repr(self.t),
                self.tool_id,
                self.sensor_id,
                &py_repr(self.value),
                self.state,
                self.recipe_id.unwrap_or(""),
                self.phase.unwrap_or(""),
                &py_repr(self.target),
                &opt(self.minutes_to_failure),
                "sim",
            ],
        )
    }
}

/// One row of [`sensor_catalog`].
#[derive(Debug, Clone, PartialEq, Serialize)]
#[non_exhaustive]
pub struct CatalogEntry {
    /// Tool id.
    pub tool_id: String,
    /// Sensor id.
    pub sensor_id: String,
    /// Sensor name.
    pub name: String,
    /// Unit.
    pub unit: String,
    /// Lower alarm limit.
    pub low_limit: Option<f64>,
    /// Upper alarm limit.
    pub high_limit: Option<f64>,
    /// This tool's gain, rounded to 6 decimals.
    pub tool_gain: f64,
    /// This tool's offset, rounded to 6 decimals.
    pub tool_offset: f64,
}

// ------------------------------------------------------------------ public

/// The template's sensors, overridden or extended by the type's own list (matched by id).
pub fn sensors_for(eq: Option<&EquipmentType>) -> Result<Vec<SensorSpec>, SensorError> {
    let Some(eq) = eq else { return Ok(Vec::new()) };
    let mut merged = match eq.sensor_template.as_deref().filter(|t| !t.is_empty()) {
        Some(name) => templates::template(name)
            .ok_or_else(|| SensorError::UnknownTemplate { equipment: eq.id.clone(), template: name.into() })?,
        None => Vec::new(),
    };
    for s in &eq.sensors {
        match merged.iter_mut().find(|m| m.id == s.id) {
            Some(m) => *m = s.clone(),
            None => merged.push(s.clone()),
        }
    }
    // a sensor linked to the process drift ages with it
    if let Some((id, aging)) = eq.drift.as_ref().and_then(|d| Some((d.sensor.as_deref()?, d.sensor_aging_per_day()?))) {
        let err = |reason| SensorError::DriftSensor { equipment: eq.id.clone(), sensor: id.into(), reason };
        let s = merged.iter_mut().find(|m| m.id == id).ok_or_else(|| err("is not among its sensors"))?;
        if s.aging_per_day != 0.0 {
            return Err(err("has an aging_per_day of its own"));
        }
        s.aging_per_day = aging;
    }
    Ok(merged)
}

/// How much of a linked drift sensor's ageing (`ProcessDrift::sensor`) the
/// sensor's run-to-run control cancels, per equipment type: the value to
/// give `ProcessDrift::apc` so that the simulator's mean added rework
/// matches the corrected readings.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[non_exhaustive]
pub struct ApcShare {
    /// Equipment type id.
    pub equipment_type: String,
    /// The linked sensor.
    pub sensor: String,
    /// Tools of the type.
    pub tools: usize,
    /// Processing stretches weighed (jobs, split by failures).
    pub jobs: usize,
    /// 1 - mean corrected ageing / mean ageing over processing time (3
    /// decimals); none without processing after a renewal.
    pub share: Option<f64>,
    /// The `ProcessDrift::apc_lag_days` with the same mean corrected ageing
    /// over the same jobs (3 decimals): the controller as a lag, so the
    /// drift levels off after a renewal as the corrected readings do.
    pub lag_days: Option<f64>,
}

/// [`ApcShare`] of each equipment type (by id) whose drift names a sensor
/// with `apc`. The ageing is linear and the controller an EWMA, so the
/// ageing's part of the correction runs on its own: per job its mean
/// ageing (at the job's middle, from the last renewal) less the correction,
/// then the correction moves by `weight` x that (clamped to
/// `max_correction`), unless the job ended in a failure; a renewal resets
/// it, as in [`for_each_reading_indexed`]. Noise, offsets, precursors and
/// the settling of readings are left out. The lag L solves sum d x L x (1 -
/// exp(-t / L)) = (1 - share) x sum d x t over the jobs (d its minutes, t
/// its days since the renewal), by bisection on ln L.
pub fn drift_apc_shares(
    index: &SensorIndex,
    tools: &BTreeMap<String, &EquipmentType>,
) -> Result<Vec<ApcShare>, SensorError> {
    assert!(index.done, "SensorIndex::finish first");
    let mut by_type: BTreeMap<&str, Tally> = BTreeMap::new();
    for (tool_id, eq) in tools {
        let Some(id) = eq.drift.as_ref().and_then(|d| d.sensor.as_deref()) else { continue };
        let specs = sensors_for(Some(eq))?;
        let Some(spec) = specs.iter().find(|s| s.id == id) else { continue };
        let Some(apc) = &spec.apc else { continue };
        let entry = by_type.entry(eq.id.as_str()).or_insert_with(|| (id.to_owned(), 0, 0, 0.0, 0.0, Vec::new()));
        entry.1 += 1;
        let tl: &[(f64, Name)] = index.changes.get(tool_id.as_str()).map_or(&[], Vec::as_slice);
        let mut renewals: Vec<f64> =
            tl.windows(2).filter(|w| &*w[0].1 == "PM" && &*w[1].1 != "PM").map(|w| w[1].0).collect();
        renewals.extend(index.repairs.get(tool_id.as_str()).map_or(&[][..], Vec::as_slice));
        renewals.sort_by(f64::total_cmp);
        let (mut c, mut seen) = (0.0, 0usize);
        for seg in index.segments.get(tool_id.as_str()).map_or(&[][..], Vec::as_slice) {
            let r = renewals.partition_point(|&x| x <= seg.t0);
            if r != seen {
                (seen, c) = (r, 0.0);
            }
            let since = if r > 0 { renewals[r - 1] } else { 0.0 };
            let days = ((seg.t0 + seg.t1) / 2.0 - since) / 1440.0;
            let aging = spec.aging_per_day * days;
            let d = seg.t1 - seg.t0;
            entry.5.push((d, days));
            entry.2 += 1;
            entry.3 += d * aging;
            entry.4 += d * (aging - c);
            let after = tl.partition_point(|x| x.0 <= seg.t1);
            if after == 0 || &*tl[after - 1].1 != "DOWN" {
                c += apc.weight * (aging - c);
                if let Some(m) = apc.max_correction {
                    c = c.clamp(-m, m);
                }
            }
        }
    }
    Ok(by_type
        .into_iter()
        .map(|(id, (sensor, tools, jobs, raw, left, stretches))| ApcShare {
            equipment_type: id.to_owned(),
            sensor,
            tools,
            jobs,
            share: (raw != 0.0).then(|| py_round(1.0 - left / raw, 3)),
            lag_days: (raw != 0.0).then(|| lag_of(&stretches, left / raw)).flatten(),
        })
        .collect())
}

/// The equipment type of every placed tool whose group's type is known.
pub fn tool_equipment<'e>(
    layout: &Layout,
    tool_groups: &[ToolGroup],
    equipment: &'e BTreeMap<String, EquipmentType>,
) -> BTreeMap<String, &'e EquipmentType> {
    let eq_type: HashMap<&str, &str> = tool_groups.iter().map(|g| (g.id.as_str(), g.equipment_type.as_str())).collect();
    layout
        .placements
        .iter()
        .filter_map(|p| {
            let eq = equipment.get(*eq_type.get(p.tool_group.as_str())?)?;
            Some((p.tool_id.clone(), eq))
        })
        .collect()
}

/// Consistency problems between steps, recipes, sensors and tool settings.
///
/// Steps and recipes are visited in id order (Python: insertion order).
pub fn check<'a>(
    ctx: &Context,
    equipment: &BTreeMap<String, EquipmentType>,
    tools: impl IntoIterator<Item = &'a str>,
) -> Result<Vec<String>, SensorError> {
    let mut issues = Vec::new();
    for s in ctx.steps.values() {
        let Some(rid) = s.recipe_id.as_deref().filter(|r| !r.is_empty()) else { continue };
        match ctx.recipes.get(rid) {
            None => issues.push(format!("step {}: unknown recipe {rid}", s.id)),
            Some(r) if r.equipment_type != s.tool_group => issues.push(format!(
                "step {}: recipe {} is for {}, step runs on {}",
                s.id, r.id, r.equipment_type, s.tool_group
            )),
            Some(_) => {}
        }
    }
    for r in ctx.recipes.values() {
        let known: HashSet<String> = sensors_for(equipment.get(&r.equipment_type))?.into_iter().map(|x| x.id).collect();
        for ph in &r.phases {
            for sid in ph.setpoints.keys().chain(ph.tolerance.keys()) {
                if !known.contains(sid) {
                    issues.push(format!("recipe {} phase {}: {} has no sensor {sid}", r.id, ph.name, r.equipment_type));
                }
            }
        }
    }
    let tools: HashSet<&str> = tools.into_iter().collect();
    for st in &ctx.settings {
        if !tools.is_empty() && !tools.contains(st.tool_id.as_str()) {
            issues.push(format!("tool setting for unknown tool {}", st.tool_id));
        }
    }
    Ok(issues)
}

/// Whether the readings depend on an event of this kind: tool states, track-ins,
/// failures, repairs, predictive maintenances. [`for_each_reading`] given only
/// these events (in time order) plus the last event, whose time ends the
/// readings, gives the same readings and alarms as given all events.
pub fn uses_event(e: &SimEvent) -> bool {
    matches!(
        e.kind,
        EventKind::ToolState
            | EventKind::TrackIn
            | EventKind::Failure
            | EventKind::Repair
            | EventKind::PredictiveMaintenance
    )
}

/// Call `f` with every reading, tool by tool (sorted), sensor by sensor, in time order.
/// Returns the `alarm` events.
pub fn for_each_reading<F>(
    events: &[SimEvent],
    tools: &BTreeMap<String, &EquipmentType>,
    sampling: &Sampling,
    ctx: &Context,
    f: F,
) -> Result<Vec<SimEvent>, SensorError>
where
    F: FnMut(&Reading<'_>) -> Result<(), SensorError>,
{
    #[allow(clippy::neg_cmp_op_on_partial_ord)] // NaN is rejected, as in Python
    if !(sampling.period_min > 0.0) {
        return Err(SensorError::Period(sampling.period_min));
    }
    // tools without sensors produce nothing: they are not in the index
    for_each_reading_indexed(&SensorIndex::of(events, tools), tools, sampling, ctx, f)
}

/// [`for_each_reading`] from a [`SensorIndex`] of the events, after its
/// [`SensorIndex::finish`]: the same readings and alarms.
pub fn for_each_reading_indexed<F>(
    index: &SensorIndex,
    tools: &BTreeMap<String, &EquipmentType>,
    sampling: &Sampling,
    ctx: &Context,
    mut f: F,
) -> Result<Vec<SimEvent>, SensorError>
where
    F: FnMut(&Reading<'_>) -> Result<(), SensorError>,
{
    #[allow(clippy::neg_cmp_op_on_partial_ord)] // NaN is rejected, as in Python
    if !(sampling.period_min > 0.0) {
        return Err(SensorError::Period(sampling.period_min));
    }
    assert!(index.done, "SensorIndex::finish first");
    let with_sensors = with_sensors(tools);
    let tools = &with_sensors;
    let end = sampling.end_min.map_or(index.horizon, |e| e.min(index.horizon));
    let mut settings: HashMap<&str, Vec<&ToolSetting>> = HashMap::new();
    let mut sorted: Vec<&ToolSetting> = ctx.settings.iter().collect();
    sorted.sort_by(|a, b| a.from_h.total_cmp(&b.from_h)); // stable, like sorted()
    for s in sorted {
        settings.entry(s.tool_id.as_str()).or_default().push(s);
    }
    let mut phase_tables: HashMap<&str, Option<PhaseTable<'_>>> = HashMap::new();
    let mut alarms = Vec::new();
    let idle: [(f64, Name); 1] = [(0.0, "IDLE".into())];

    for (tool_id, eq) in tools {
        let tl: &[(f64, Name)] = index.changes.get(tool_id.as_str()).map_or(&idle, Vec::as_slice);
        let tl_t: Vec<f64> = tl.iter().map(|c| c.0).collect();
        let segs: &[Segment] = index.segments.get(tool_id.as_str()).map_or(&[], Vec::as_slice);
        let seg_t: Vec<f64> = segs.iter().map(|s| s.t0).collect();
        let fails: &[(f64, f64)] = index.failures.get(tool_id.as_str()).map_or(&[], Vec::as_slice);
        let hist: &[&ToolSetting] = settings.get(tool_id.as_str()).map_or(&[], Vec::as_slice);
        let hist_t: Vec<f64> = hist.iter().map(|s| s.from_h * 60.0).collect();
        let window = eq.degradation_window_h * 60.0;
        // renewals for ageing: the end of each PM, and each repair
        let mut renewals: Vec<f64> =
            tl.windows(2).filter(|w| &*w[0].1 == "PM" && &*w[1].1 != "PM").map(|w| w[1].0).collect();
        renewals.extend(index.repairs.get(tool_id.as_str()).map_or(&[][..], Vec::as_slice));
        renewals.sort_by(f64::total_cmp);

        // faults of a common cause, drawn once per tool (stream `fault:common:{name}`)
        let mut common: BTreeMap<String, Vec<(f64, f64)>> = BTreeMap::new();
        for spec in sensors_for(Some(eq))? {
            let faults = match spec.fault.as_ref() {
                None => Vec::new(),
                Some(f) => match &f.common {
                    Some(c) => common
                        .entry(c.clone())
                        .or_insert_with(|| {
                            let mut rng = tool_rng(sampling.seed, tool_id, &format!("fault:common:{c}"));
                            fault_intervals(f, &mut rng, index.horizon)
                        })
                        .clone(),
                    None => {
                        let mut rng = tool_rng(sampling.seed, tool_id, &format!("fault:{}", spec.id));
                        fault_intervals(f, &mut rng, index.horizon)
                    }
                },
            };
            let mut stuck: Option<f64> = None;
            let mut last_value: Option<f64> = None;
            let step_min = spec.period_min.unwrap_or(sampling.period_min);
            let mut noise = tool_rng(sampling.seed, tool_id, &format!("sensor:{}", spec.id));
            // noise bursts draw from a stream of their own
            let mut burst = tool_rng(sampling.seed, tool_id, &format!("burst:{}", spec.id));
            let (base_gain, base_offset) = tool_variation(sampling.seed, tool_id, &spec);
            let mut y: Option<f64> = None;
            let mut prev_t = 0.0;
            let mut last_target: Option<f64> = None;
            let mut changed_at = f64::NEG_INFINITY;
            let mut out_of_limits = false;
            // run-to-run control: the correction, the current job's deviations, renewals seen
            let (mut apc_c, mut apc_sum, mut apc_n) = (0.0, 0.0, 0usize);
            let (mut apc_job, mut apc_renewals): (Option<usize>, usize) = (None, 0);
            let mut apc_alarmed = false;
            // jobs since the start or the last renewal, and the baseline correction
            let (mut apc_jobs, mut apc_base): (u32, Option<f64>) = (0, None);
            let mut k = (sampling.start_min / step_min - 1e-9).ceil() as i64;
            loop {
                let t = k as f64 * step_min;
                #[allow(clippy::neg_cmp_op_on_partial_ord)] // `while t <= end` in Python
                if !(t <= end) {
                    break;
                }
                k += 1;
                let i = tl_t.partition_point(|&x| x <= t);
                let state: &str = if i > 0 { &tl[i - 1].1 } else { "IDLE" };

                // recipe phase, if the tool is processing a step with a recipe
                let (mut recipe_id, mut phase_name, mut setpoint) = (None, None, None);
                let (mut lo, mut hi) = (spec.low_limit, spec.high_limit);
                let j = seg_t.partition_point(|&x| x <= t);
                let job = (state == "PROD" && j > 0 && segs[j - 1].t0 <= t && t < segs[j - 1].t1).then(|| j - 1);
                if let Some(apc) = &spec.apc {
                    let r = renewals.partition_point(|&x| x <= t);
                    if r != apc_renewals {
                        // a PM or repair: the controller starts afresh, and the
                        // deviations of a job cut short by the failure are dropped
                        (apc_renewals, apc_c, apc_sum, apc_n, apc_alarmed) = (r, 0.0, 0.0, 0, false);
                        (apc_jobs, apc_base) = (0, None);
                    }
                    if job != apc_job {
                        // a job ended: move the correction by its mean deviation
                        // (not for a job a failure cut short)
                        if apc_n > 0 && state != "DOWN" {
                            apc_c += apc.weight * (apc_sum / apc_n as f64);
                            if let Some(m) = apc.max_correction {
                                apc_c = apc_c.clamp(-m, m);
                            }
                            // the controller's effort as a condition signal, or
                            // its change from the tool's baseline
                            apc_jobs += 1;
                            let reference = match apc.baseline_jobs {
                                None => Some(0.0),
                                Some(n) if apc_base.is_none() && apc_jobs >= n => {
                                    apc_base = Some(apc_c);
                                    None // the baseline itself raises none
                                }
                                Some(_) => apc_base,
                            };
                            if let (Some(limit), Some(reference)) = (apc.alarm_correction, reference) {
                                let change = apc_c - reference;
                                // once until the next PM or repair: a correction
                                // hovering at the limit would chatter
                                if change.abs() >= limit && !apc_alarmed {
                                    let mut e = SimEvent::new(t, EventKind::Alarm);
                                    e.tool_id = Some(tool_id.as_str().into());
                                    e.sensor_id = Some(format!("{}:apc", spec.id).into());
                                    e.value = Some(py_round(change, 6));
                                    e.state = Some(state.into());
                                    alarms.push(e);
                                    apc_alarmed = true;
                                }
                            }
                        }
                        (apc_sum, apc_n, apc_job) = (0.0, 0, job);
                    }
                }
                if let Some(j) = job {
                    let seg = &segs[j];
                    let table = phase_tables.entry(&seg.step_id).or_insert_with(|| PhaseTable::of(ctx, &seg.step_id));
                    if let Some(table) = table {
                        let elapsed = seg.elapsed0 + (t - seg.t0);
                        let n = table.phases.len();
                        let phase = &table.phases[table.ends.partition_point(|&e| e <= elapsed).min(n - 1)];
                        recipe_id = ctx.steps[&*seg.step_id].recipe_id.as_deref();
                        phase_name = Some(phase.name.as_str());
                        if let Some(&sp) = phase.setpoints.get(&spec.id) {
                            setpoint = Some(sp);
                            (lo, hi) = band(&spec, sp, phase);
                        }
                    }
                }
                let target = setpoint.unwrap_or_else(|| level(&spec, state));

                // precursor drift before the next failure
                let next = fails.partition_point(|&(_, end)| end < t);
                let mtf = fails.get(next).map(|&(ft, _)| ft - t);
                let mut goal = target;
                if let Some(m) = mtf {
                    if window > 0.0 && m <= window && spec.drift_states.iter().any(|s| s == state) {
                        goal += spec.drift_to_failure * (1.0 - m / window);
                    }
                }
                // ageing since the last PM or repair (not a failure precursor)
                if spec.aging_per_day != 0.0 && spec.drift_states.iter().any(|s| s == state) {
                    let r = renewals.partition_point(|&x| x <= t);
                    let since = if r > 0 { renewals[r - 1] } else { 0.0 };
                    goal += spec.aging_per_day * (t - since) / 1440.0;
                }

                // first-order response
                let yv = match y {
                    Some(yv) if spec.time_constant_min != 0.0 => {
                        yv + (goal - yv) * (1.0 - math::exp(-(t - prev_t) / spec.time_constant_min))
                    }
                    _ => goal,
                };
                y = Some(yv);
                prev_t = t;
                if last_target != Some(target) {
                    (last_target, changed_at) = (Some(target), t);
                }
                let settled = t - changed_at >= SETTLE_TAUS * spec.time_constant_min;

                // this tool's own gain/offset, then its setting history
                let (mut gain, mut offset) = (base_gain, base_offset);
                let h = hist_t.partition_point(|&x| x <= t);
                if h > 0 {
                    gain *= hist[h - 1].gains.get(&spec.id).copied().unwrap_or(1.0);
                    offset += hist[h - 1].offsets.get(&spec.id).copied().unwrap_or(0.0);
                }
                let mut value = gain * yv + offset;
                let drifting = spec.drift_states.iter().any(|s| s == state);
                if spec.apc.is_some() && drifting {
                    value -= apc_c;
                }
                if spec.noise_std != 0.0 {
                    value += noise.gauss(0.0, spec.noise_std);
                }
                let mut value = py_round(value, 6);
                // a fault of the sensor itself
                let next_fault = faults.partition_point(|&(_, end)| end <= t);
                let sensor_fault = match (spec.fault.as_ref(), faults.get(next_fault)) {
                    (Some(fault), Some(&(start, _))) if start <= t => Some(fault),
                    _ => None,
                };
                match sensor_fault.map(|f| (f.kind, f)) {
                    Some((SensorFaultKind::Stuck, _)) => {
                        value = *stuck.get_or_insert(last_value.unwrap_or(value));
                    }
                    Some((SensorFaultKind::Noise, fault)) => {
                        value = py_round(value + burst.gauss(0.0, fault.noise_std), 6);
                    }
                    Some((SensorFaultKind::Dropout, _)) => continue, // no reading, no limit check
                    Some((_, fault)) => value = py_round(value + fault.offset, 6),
                    None => stuck = None,
                }
                last_value = Some(value);
                if spec.apc.is_some() && job.is_some() && settled && sensor_fault.is_none() {
                    apc_sum += value - target;
                    apc_n += 1;
                }

                if drifting && settled {
                    let bad = lo.is_some_and(|l| value < l) || hi.is_some_and(|h| value > h);
                    if bad && !out_of_limits {
                        let mut e = SimEvent::new(t, EventKind::Alarm);
                        e.tool_id = Some(tool_id.as_str().into());
                        e.sensor_id = Some(spec.id.as_str().into());
                        e.value = Some(value);
                        e.state = Some(state.into());
                        alarms.push(e);
                    }
                    out_of_limits = bad;
                }
                f(&Reading {
                    t: py_round(t, 3),
                    tool_id,
                    sensor_id: &spec.id,
                    value,
                    state,
                    recipe_id,
                    phase: phase_name,
                    target: py_round(target, 6),
                    minutes_to_failure: mtf.map(|m| py_round(m, 3)),
                    sensor_fault: sensor_fault.map(|f| f.kind),
                })?;
            }
        }
    }
    Ok(alarms)
}

/// How well sensor alarms foretell the failures of one equipment type: the
/// numbers to calibrate its `ConditionMonitoring` from (ADR 0007).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[non_exhaustive]
pub struct AlarmStats {
    /// Equipment type id.
    pub equipment_type: String,
    /// Tools of the type.
    pub tools: usize,
    /// Failures, averted ones (`predictive_maintenance`) included.
    pub failures: usize,
    /// Failures with an alarm in their degradation window before them.
    pub detected: usize,
    /// `detected / failures` (3 decimals): the monitoring's `recall`.
    pub recall: Option<f64>,
    /// Median hours from a detected failure's first alarm to the failure (2 decimals): its `lead_h`.
    pub lead_h: Option<f64>,
    /// Alarms in no failure's degradation window.
    pub false_alarms: usize,
    /// False alarms per week and tool (3 decimals): its `false_alarms_per_week`.
    pub false_alarms_per_week: f64,
}

/// [`AlarmStats`] per equipment type (sorted by id) from the simulated
/// events and the sensor `alarm` events of [`for_each_reading`]. An alarm
/// foretells a failure when it falls in the failure's degradation window,
/// after the previous failure ended; time runs to the last event.
pub fn alarm_stats(
    events: &[SimEvent],
    alarms: &[SimEvent],
    tools: &BTreeMap<String, &EquipmentType>,
) -> Vec<AlarmStats> {
    let horizon = events.iter().chain(alarms).map(|e| e.t).fold(0.0, f64::max);
    let mut fails: HashMap<&str, Vec<(f64, f64)>> = HashMap::new();
    for e in events {
        let Some(tool) = e.tool_id.as_deref() else { continue };
        match e.kind {
            EventKind::Failure => fails.entry(tool).or_default().push((e.t, e.t)),
            EventKind::PredictiveMaintenance => {
                fails.entry(tool).or_default().push((e.t + e.value.unwrap_or(0.0), e.t));
            }
            _ => {}
        }
    }
    let mut alarm_t: HashMap<&str, Vec<f64>> = HashMap::new();
    for a in alarms.iter().filter(|a| a.kind == EventKind::Alarm) {
        if let Some(tool) = a.tool_id.as_deref() {
            alarm_t.entry(tool).or_default().push(a.t);
        }
    }
    let mut by_type: BTreeMap<&str, (usize, usize, usize, Vec<f64>, usize)> = BTreeMap::new();
    for (tool, eq) in tools {
        let entry = by_type.entry(eq.id.as_str()).or_default();
        entry.0 += 1;
        let window = eq.degradation_window_h * 60.0;
        let fs: &[(f64, f64)] = fails.get(tool.as_str()).map_or(&[], Vec::as_slice);
        let mut ts: Vec<f64> = alarm_t.get(tool.as_str()).cloned().unwrap_or_default();
        ts.sort_by(f64::total_cmp);
        let mut foretelling = vec![false; ts.len()];
        let mut prev_end = f64::NEG_INFINITY;
        for &(ft, end) in fs {
            entry.1 += 1;
            let from = (ft - window).max(prev_end);
            let first = ts.partition_point(|&t| t < from);
            let last = ts.partition_point(|&t| t <= end);
            if first < last {
                entry.2 += 1;
                entry.3.push((ft - ts[first]) / 60.0);
                foretelling[first..last].iter_mut().for_each(|x| *x = true);
            }
            prev_end = end;
        }
        entry.4 += foretelling.iter().filter(|&&x| !x).count();
    }
    let weeks = horizon / (7.0 * 24.0 * 60.0);
    by_type
        .into_iter()
        .map(|(id, (n, failures, detected, mut leads, false_alarms))| {
            leads.sort_by(f64::total_cmp);
            let median = (!leads.is_empty()).then(|| {
                let m = leads.len() / 2;
                if leads.len() % 2 == 1 { leads[m] } else { (leads[m - 1] + leads[m]) / 2.0 }
            });
            AlarmStats {
                equipment_type: id.to_owned(),
                tools: n,
                failures,
                detected,
                recall: (failures > 0).then(|| py_round(detected as f64 / failures as f64, 3)),
                lead_h: median.map(|m| py_round(m, 2)),
                false_alarms,
                false_alarms_per_week: if weeks > 0.0 {
                    py_round(false_alarms as f64 / (n as f64 * weeks), 3)
                } else {
                    0.0
                },
            }
        })
        .collect()
}

/// Per type: sensor, tools, jobs, ageing, ageing left, (minutes, days since renewal) per job.
type Tally = (String, usize, usize, f64, f64, Vec<(f64, f64)>);

/// The lag L with sum d x L x (1 - exp(-t / L)) = `left` x sum d x t over
/// the (d, t) `stretches` (`left`: the share of the ageing left, in (0, 1)).
fn lag_of(stretches: &[(f64, f64)], left: f64) -> Option<f64> {
    if !(left > 0.0 && left < 1.0) {
        return None;
    }
    let target = left * stretches.iter().map(|&(d, t)| d * t).sum::<f64>();
    let held = |lag: f64| stretches.iter().map(|&(d, t)| d * lag * (1.0 - math::exp(-t / lag))).sum::<f64>();
    let (mut lo, mut hi) = (math::ln(1e-6), math::ln(1e6));
    for _ in 0..100 {
        let mid = 0.5 * (lo + hi);
        if held(math::exp(mid)) < target {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    Some(py_round(math::exp(0.5 * (lo + hi)), 3))
}

/// (start, end) of a sensor's faults up to `horizon`: exponential gaps of
/// mean one week / `per_week` between the end of one and the start of the next.
fn fault_intervals(fault: &SensorFault, rng: &mut PyRandom, horizon: f64) -> Vec<(f64, f64)> {
    let rate = fault.per_week / (7.0 * 24.0 * 60.0);
    let mut out = Vec::new();
    let mut t = 0.0;
    loop {
        t += rng.expovariate(rate);
        if t > horizon {
            return out;
        }
        let end = t + fault.duration_h * 60.0;
        out.push((t, end));
        t = end;
    }
}

/// All readings and the alarm events, collected.
pub fn readings(
    events: &[SimEvent],
    tools: &BTreeMap<String, &EquipmentType>,
    sampling: &Sampling,
    ctx: &Context,
) -> Result<(Vec<SensorReading>, Vec<SimEvent>), SensorError> {
    let mut rows = Vec::new();
    let alarms = for_each_reading(events, tools, sampling, ctx, |r| {
        rows.push(r.to_reading());
        Ok(())
    })?;
    Ok((rows, alarms))
}

/// Stream readings as long-format CSV (header first); return (rows written, alarm events).
pub fn write_csv_to(
    w: &mut impl Write,
    events: &[SimEvent],
    tools: &BTreeMap<String, &EquipmentType>,
    sampling: &Sampling,
    ctx: &Context,
) -> Result<(usize, Vec<SimEvent>), SensorError> {
    let faults = has_sensor_faults(tools)?;
    if faults {
        writeln_crlf(w, &CSV_FIELDS_WITH_FAULT)?;
    } else {
        writeln_crlf(w, &CSV_FIELDS)?;
    }
    let mut n = 0;
    let alarms = for_each_reading(events, tools, sampling, ctx, |r| {
        n += 1;
        if faults {
            r.write_csv_line_with_fault(w)?
        } else {
            r.write_csv_line(w)?
        }
        Ok(())
    })?;
    Ok((n, alarms))
}

/// [`write_csv_to`] a file, creating its directory.
pub fn write_csv(
    path: &Path,
    events: &[SimEvent],
    tools: &BTreeMap<String, &EquipmentType>,
    sampling: &Sampling,
    ctx: &Context,
) -> Result<(usize, Vec<SimEvent>), SensorError> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut w = BufWriter::new(std::fs::File::create(path)?);
    let res = write_csv_to(&mut w, events, tools, sampling, ctx)?;
    w.flush()?;
    Ok(res)
}

/// One row per (tool, sensor): name, unit, limits and that tool's own gain and offset.
pub fn sensor_catalog(tools: &BTreeMap<String, &EquipmentType>, seed: u64) -> Result<Vec<CatalogEntry>, SensorError> {
    let mut rows = Vec::new();
    for (tid, eq) in tools {
        for s in sensors_for(Some(eq))? {
            let (gain, offset) = tool_variation(seed, tid, &s);
            rows.push(CatalogEntry {
                tool_id: tid.clone(),
                sensor_id: s.id,
                name: s.name,
                unit: s.unit,
                low_limit: s.low_limit,
                high_limit: s.high_limit,
                tool_gain: py_round(gain, 6),
                tool_offset: py_round(offset, 6),
            });
        }
    }
    Ok(rows)
}

// ---------------------------------------------------------------- internals

/// A field as `csv.writer` writes it with `QUOTE_MINIMAL`.
fn csv_field(s: &str) -> std::borrow::Cow<'_, str> {
    if s.contains([',', '"', '\r', '\n']) { format!("\"{}\"", s.replace('"', "\"\"")).into() } else { s.into() }
}

fn writeln_crlf(w: &mut impl Write, fields: &[&str]) -> io::Result<()> {
    for (i, f) in fields.iter().enumerate() {
        if i > 0 {
            w.write_all(b",")?;
        }
        w.write_all(csv_field(f).as_bytes())?;
    }
    w.write_all(b"\r\n")
}

fn tool_variation(seed: u64, tool_id: &str, spec: &SensorSpec) -> (f64, f64) {
    let mut rng = tool_rng(seed, tool_id, &format!("variation:{}", spec.id));
    let gain = 1.0 + if spec.tool_gain_std != 0.0 { rng.gauss(0.0, spec.tool_gain_std) } else { 0.0 };
    let offset = if spec.tool_offset_std != 0.0 { rng.gauss(0.0, spec.tool_offset_std) } else { 0.0 };
    (gain, offset)
}

/// `level.get(state, level.get("IDLE", 0.0))`
fn level(spec: &SensorSpec, state: &str) -> f64 {
    spec.level.get(state).or_else(|| spec.level.get("IDLE")).copied().unwrap_or(0.0)
}

fn band(spec: &SensorSpec, setpoint: f64, phase: &RecipePhase) -> (Option<f64>, Option<f64>) {
    if let Some(&tol) = phase.tolerance.get(&spec.id) {
        return (Some(setpoint - tol), Some(setpoint + tol));
    }
    let r = spec.level.get("PROD").copied().unwrap_or_else(|| level(spec, "IDLE"));
    (spec.low_limit.map(|lo| setpoint - (r - lo)), spec.high_limit.map(|hi| setpoint + (hi - r)))
}

/// Phase end times (min of processing) of a step's recipe.
struct PhaseTable<'c> {
    ends: Vec<f64>,
    phases: &'c [RecipePhase],
}

impl<'c> PhaseTable<'c> {
    fn of(ctx: &'c Context, step_id: &str) -> Option<Self> {
        let step = ctx.steps.get(step_id)?;
        let recipe = ctx.recipes.get(step.recipe_id.as_deref().filter(|r| !r.is_empty())?)?;
        let total = py_sum(recipe.phases.iter().map(|p| p.duration));
        let mut acc = 0.0;
        let ends = recipe
            .phases
            .iter()
            .map(|p| {
                acc += p.duration / total * step.process_time_min;
                acc
            })
            .collect();
        Some(Self { ends, phases: &recipe.phases })
    }
}

/// A stretch of processing time on one tool (DOWN splits a job into segments).
struct Segment {
    t0: f64,
    t1: f64,
    step_id: Name,
    /// processing minutes already done in this job at `t0`
    elapsed0: f64,
}

/// What the readings need from the events, per tool: built one event at a
/// time ([`SensorIndex::push`], in time order), so a run's events need not be
/// held to make its readings ([`for_each_reading_indexed`]).
pub struct SensorIndex {
    /// The tools with sensors.
    tools: HashSet<String>,
    changes: HashMap<Name, Vec<(f64, Name)>>,
    /// Per tool: (failure time, end of its precursor drift) in time order;
    /// an averted failure (`predictive_maintenance`) ends at the maintenance.
    failures: HashMap<Name, Vec<(f64, f64)>>,
    /// Per tool: repair times, in time order.
    repairs: HashMap<Name, Vec<f64>>,
    segments: HashMap<Name, Vec<Segment>>,
    horizon: f64,
    /// tool -> (step_id, elapsed) of its current job
    job: HashMap<Name, (Name, f64)>,
    prod_since: HashMap<Name, f64>,
    done: bool,
}

impl SensorIndex {
    /// An empty index for the tools with sensors among `tools`.
    pub fn new(tools: &BTreeMap<String, &EquipmentType>) -> Self {
        Self {
            tools: with_sensors(tools).into_keys().collect(),
            changes: HashMap::new(),
            failures: HashMap::new(),
            repairs: HashMap::new(),
            segments: HashMap::new(),
            horizon: 0.0,
            job: HashMap::new(),
            prod_since: HashMap::new(),
            done: false,
        }
    }

    /// The index of `events` (in time order).
    pub fn of(events: &[SimEvent], tools: &BTreeMap<String, &EquipmentType>) -> Self {
        let mut ix = Self::new(tools);
        for e in events {
            ix.push(e);
        }
        ix.finish();
        ix
    }

    /// Takes the next event (any kind; its time may end the readings).
    pub fn push(&mut self, e: &SimEvent) {
        self.horizon = self.horizon.max(e.t);
        if !uses_event(e) {
            return;
        }
        let Some(tool) = e.tool_id.as_ref().filter(|t| self.tools.contains(&***t)) else { return };
        match e.kind {
            EventKind::ToolState => {
                let state = e.state.clone().unwrap_or_else(|| "".into());
                let prod = &*state == "PROD";
                let idle = &*state == "IDLE";
                self.changes.entry(tool.clone()).or_default().push((e.t, state));
                if prod {
                    self.prod_since.insert(tool.clone(), e.t);
                } else {
                    self.close(tool, e.t);
                    if idle {
                        self.job.remove(tool);
                    }
                }
            }
            EventKind::TrackIn => {
                if let Some(step) = e.step_id.as_ref().filter(|s| !s.is_empty()) {
                    // the first lot of a batch starts the job
                    self.job.entry(tool.clone()).or_insert((step.clone(), 0.0));
                }
            }
            EventKind::Failure => self.failures.entry(tool.clone()).or_default().push((e.t, e.t)),
            EventKind::Repair => self.repairs.entry(tool.clone()).or_default().push(e.t),
            EventKind::PredictiveMaintenance => {
                let ahead = e.value.unwrap_or(0.0);
                self.failures.entry(tool.clone()).or_default().push((e.t + ahead, e.t));
            }
            _ => {}
        }
    }

    /// Ends the jobs still running at the last event's time (once; the
    /// readings call it).
    pub fn finish(&mut self) {
        if std::mem::replace(&mut self.done, true) {
            return;
        }
        let open: Vec<Name> = self.prod_since.keys().cloned().collect();
        for tool in open {
            self.close(&tool, self.horizon);
        }
    }

    fn close(&mut self, tool: &Name, t: f64) {
        let Some(t0) = self.prod_since.remove(tool) else { return };
        if let Some((step_id, elapsed)) = self.job.get(tool).cloned() {
            if t > t0 {
                self.segments.entry(tool.clone()).or_default().push(Segment {
                    t0,
                    t1: t,
                    step_id: step_id.clone(),
                    elapsed0: elapsed,
                });
            }
            self.job.insert(tool.clone(), (step_id, elapsed + (t - t0)));
        }
    }
}

/// The tools of `tools` that have sensors.
fn with_sensors<'a>(tools: &BTreeMap<String, &'a EquipmentType>) -> BTreeMap<String, &'a EquipmentType> {
    tools
        .iter()
        .filter(|(_, eq)| sensors_for(Some(eq)).map_or(true, |s| !s.is_empty()))
        .map(|(id, eq)| (id.clone(), *eq))
        .collect()
}
