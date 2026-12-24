//! `smt2020-xlsx`: the SMT2020 semiconductor manufacturing testbed (Kopp,
//! Hassoun, Kalir and Mönch, IEEE Trans. Semicond. Manuf. 33(4), 2020).
//!
//! Reads one model workbook (`SMT_2020_Model_Data_-_HVLM.xlsx` and its
//! siblings LVHM, HVLM_E, LVHM_E) into a `fabspec-json` document. The
//! workbooks carry no license, so wafertwin does not ship them: download them
//! from the authors (FernUni Hagen) or the SMAT2022 repository.
//!
//! | sheet | becomes |
//! | --- | --- |
//! | `Toolgroups` | one equipment type and one tool group (fixed `count`) per tool group |
//! | `Breakdown` | `mtbf_h`, `mttr_h` (exponential); area and tool-group events on one group are merged by rate |
//! | `Route_*` | a route; per step `process_time_min` and `batch_size_lots` (below) |
//! | `Lotrelease` | one product per lot type, with WSPM from the release interval, `due_flow_factor` from the due date, `priority` and `super_hot` |
//! | `Lotrelease ... Engineering` (`_E` models) | the lot types without a release interval: released at the listed lots' mean interval, with their mean wafers a lot and due allowance (the list itself is not modelled); a lot type with neither is not released |
//! | `PM` | `pm` plans of the equipment types: time based (`every_h`, `first_h`) or counter based (`every_wafers`), with the mean duration |
//!
//! Process time per job: the mean (a uniform `OFFSET` becomes
//! `process_time_offset_min`, scaled like the mean), as a
//! `Lot`, `n` x mean per `Wafer` (n = wafers per lot), or mean + (n - 1) x the
//! cascading interval on cascading tools; `Batch` steps run up to
//! `batch max / n` lots. The tool group's loading and unloading times are added.
//! Sampled steps (`PROCESSING PROBABILITY in % (Sampling)`, mostly metrology)
//! keep their full time and get `sampling_probability`: the simulator lets
//! that share of lots run them.
//!
//! Setups: a step's `SETUP` becomes `setup`, `SETUP TIME` its `setup_min`
//! and `WHEN` = always `setup_always`; the `Setups` sheet's changes (from
//! `CURRENT SETUP`, or from any state when it is empty, to `NEW SETUP`)
//! become `setup_changes` of the groups that use those states, with `MINMAL
//! NUMBER OF RUNS` as their `min_runs` (a setup campaign). Groups with
//! `Setupavoidancerule` dispatch with `ls`; so do groups whose steps need
//! setups and whose `Ranking` columns name `Least Setuptime` (priorities come
//! first in every group anyway); the others with `fifo`.
//!
//! Rework: `REWORK PROBABILITY in %` becomes `rework_probability` and `STEP
//! FOR REWORK` (this or an earlier step) `rework_to`. Critical queue times:
//! `CQT` (with `CQTUNITS`) and `STEP FOR CRITICAL QUEUE TIME` become a
//! `queue_time_limit` on the earlier of the two steps, ending at the later.
//! LTL dedication: `STEP FOR LTL DEDICATION` names another step of the same
//! tool group; the later of the two gets `dedicated_to` the earlier (the
//! published workbooks give it at the earlier step, pointing forward).
//!
//! The `Setup_Matrix_*` sheets (setup times from step to step) are checked
//! against the setup states' changes and the result noted; in the published
//! workbooks they agree but for one cell.
//!
//! Not modelled yet, and reported in [`Import::notes`]:
//! the groups' other dispatching rules (wafertwin always puts priorities first) and the `Transport` sheet (the AMHS model
//! sets transport times; `Scenario::transport_min` and `transport_offset_min` can use SMT2020's uniform ones).
//! Equipment footprints are not part of SMT2020: every tool gets a generic
//! 2 m x 3 m (1 m x 1 m for `Delay` groups, which stand for waiting, not tools).

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs::File;
use std::io::BufReader;
use std::path::Path;

use calamine::{Data, Range, Reader, Xlsx, open_workbook};
use serde_json::{Value, json};
use wafertwin_core::CoreError;
use wafertwin_core::plugins::IngestPlugin;

/// Minutes in a month, as in wafertwin-capacity (WSPM <-> release interval).
pub const MINUTES_PER_MONTH: f64 = 30.0 * 24.0 * 60.0;

/// Footprint of a tool (m); SMT2020 has none.
pub const TOOL_FOOTPRINT_M: (f64, f64) = (2.0, 3.0);

/// Footprint of a place in a `Delay` group (m).
pub const DELAY_FOOTPRINT_M: (f64, f64) = (1.0, 1.0);

/// A converted workbook.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct Import {
    /// The `fabspec-json` document, with `tool_groups`.
    pub spec: Value,
    /// What the workbook has that wafertwin does not model, one line each.
    pub notes: Vec<String>,
}

/// The `smt2020-xlsx` reader.
#[derive(Debug, Clone, Copy, Default)]
pub struct Smt2020Xlsx;

impl Smt2020Xlsx {
    /// Registry name.
    pub const NAME: &'static str = "smt2020-xlsx";
}

impl IngestPlugin for Smt2020Xlsx {
    fn can_read(&self, path: &Path) -> bool {
        path.extension().is_some_and(|e| e.eq_ignore_ascii_case("xlsx"))
    }

    fn read(&self, path: &Path) -> Result<Value, CoreError> {
        let mut import = read(path)?;
        import.spec["notes"] = json!(import.notes);
        Ok(import.spec)
    }
}

fn err(msg: impl Into<String>) -> CoreError {
    CoreError::Plugin(msg.into())
}

/// Engineering lots of one lot type, listed one by one.
struct Listed {
    lots: usize,
    /// First and last start (days).
    first: f64,
    last: f64,
    /// Mean wafers a lot.
    wafers: f64,
    /// Mean days from start to due date.
    allowance_days: Option<f64>,
}

/// The `Lotrelease ... Engineering` sheets (`_E` models): their lots by lot
/// type (the lot name without its `_n` number).
fn engineering_lots(sheets: &BTreeMap<String, Range<Data>>) -> HashMap<String, Listed> {
    let mut out: HashMap<String, (usize, f64, f64, f64, f64, usize)> = HashMap::new();
    for (name, range) in sheets {
        let lower = name.to_lowercase();
        if !(lower.starts_with("lotrelease") && lower.contains("engineering")) {
            continue;
        }
        let t = Table::new(name, range);
        for row in &t.rows {
            let (Some(lot), Some(start)) = (t.text(row, "LOT NAME/TYPE"), t.num(row, "START DATE")) else { continue };
            let kind = match lot.rsplit_once('_') {
                Some((head, n)) if !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) => head.to_string(),
                _ => lot,
            };
            let e = out.entry(kind).or_insert((0, f64::INFINITY, f64::NEG_INFINITY, 0.0, 0.0, 0));
            e.0 += 1;
            e.1 = e.1.min(start);
            e.2 = e.2.max(start);
            e.3 += t.num(row, "WAFERS PER LOT").unwrap_or(25.0);
            if let Some(due) = t.num(row, "DUE DATE") {
                e.4 += due - start;
                e.5 += 1;
            }
        }
    }
    out.into_iter()
        .map(|(k, (lots, first, last, wafers, days, dated))| {
            let listed = Listed {
                lots,
                first,
                last,
                wafers: wafers / lots as f64,
                allowance_days: (dated > 0).then_some(days / dated as f64),
            };
            (k, listed)
        })
        .collect()
}

/// Reads an SMT2020 model workbook.
pub fn read(path: &Path) -> Result<Import, CoreError> {
    let sheets = read_sheets(path)?;
    convert(&sheets).map_err(|e| err(format!("{}: {e}", path.display())))
}

/// All sheets of a workbook by name.
pub(crate) fn read_sheets(path: &Path) -> Result<BTreeMap<String, Range<Data>>, CoreError> {
    let mut wb: Xlsx<BufReader<File>> = open_workbook(path).map_err(|e| err(format!("{}: {e}", path.display())))?;
    let mut sheets = BTreeMap::new();
    for name in wb.sheet_names() {
        let range = wb.worksheet_range(&name).map_err(|e| err(format!("{}: sheet {name}: {e}", path.display())))?;
        sheets.insert(name, range);
    }
    Ok(sheets)
}

/// One sheet with a header row.
pub(crate) struct Table<'a> {
    name: &'a str,
    cols: HashMap<String, usize>,
    pub(crate) rows: Vec<&'a [Data]>,
}

impl<'a> Table<'a> {
    pub(crate) fn new(name: &'a str, range: &'a Range<Data>) -> Self {
        let mut rows = range.rows().filter(|r| r.iter().any(|c| !matches!(c, Data::Empty)));
        let mut cols = HashMap::new();
        if let Some(header) = rows.next() {
            for (i, c) in header.iter().enumerate() {
                // the first of equal headers wins (routes have two OFFSET columns)
                cols.entry(text(c).unwrap_or_default().to_uppercase()).or_insert(i);
            }
        }
        Self { name, cols, rows: rows.collect() }
    }

    fn col(&self, header: &str) -> Result<usize, String> {
        self.cols.get(header).copied().ok_or_else(|| format!("sheet {}: no column {header:?}", self.name))
    }

    pub(crate) fn text(&self, row: &[Data], header: &str) -> Option<String> {
        row.get(*self.cols.get(header)?).and_then(text)
    }

    pub(crate) fn num(&self, row: &[Data], header: &str) -> Option<f64> {
        row.get(*self.cols.get(header)?).and_then(num)
    }

    pub(crate) fn need_text(&self, row: &[Data], header: &str) -> Result<String, String> {
        self.col(header)?;
        self.text(row, header).ok_or_else(|| format!("sheet {}: empty {header:?} in a row", self.name))
    }

    pub(crate) fn need_num(&self, row: &[Data], header: &str) -> Result<f64, String> {
        self.col(header)?;
        self.num(row, header).ok_or_else(|| format!("sheet {}: {header:?} is not a number in a row", self.name))
    }

    /// `value` in `value_col` converted to minutes with the unit in `unit_col`.
    fn minutes(&self, row: &[Data], value_col: &str, unit_col: &str) -> Result<Option<f64>, String> {
        let Some(v) = self.num(row, value_col) else { return Ok(None) };
        let unit = self.text(row, unit_col).unwrap_or_else(|| "min".into());
        Ok(Some(v * minutes_per(&unit).ok_or_else(|| format!("sheet {}: unknown unit {unit:?}", self.name))?))
    }
}

fn text(c: &Data) -> Option<String> {
    match c {
        Data::String(s) | Data::DateTimeIso(s) | Data::DurationIso(s) => {
            let s = s.trim();
            (!s.is_empty()).then(|| s.to_string())
        }
        Data::Int(i) => Some(i.to_string()),
        Data::Float(f) if f.fract() == 0.0 && f.abs() < 1e15 => Some(format!("{}", *f as i64)),
        Data::Float(f) => Some(f.to_string()),
        Data::Bool(b) => Some(b.to_string()),
        Data::DateTime(d) => Some(d.as_f64().to_string()),
        Data::Error(_) | Data::Empty => None,
    }
}

fn num(c: &Data) -> Option<f64> {
    match c {
        Data::Int(i) => Some(*i as f64),
        Data::Float(f) => Some(*f),
        Data::DateTime(d) => Some(d.as_f64()), // days since 1899-12-30
        Data::String(s) => s.trim().parse().ok(),
        _ => None,
    }
}

fn minutes_per(unit: &str) -> Option<f64> {
    Some(match unit.trim().to_lowercase().as_str() {
        "s" | "sec" | "second" | "seconds" => 1.0 / 60.0,
        "min" | "minute" | "minutes" => 1.0,
        "h" | "hr" | "hour" | "hours" => 60.0,
        "d" | "day" | "days" => 24.0 * 60.0,
        "week" | "weeks" | "wk" => 7.0 * 24.0 * 60.0,
        _ => return None,
    })
}

struct Group {
    area: String,
    count: u32,
    handling_min: f64,
    delay: bool,
    /// failure rates (1/min) and their mean repair times (min)
    downs: Vec<(f64, f64)>,
    /// `Maintenance` plans as JSON
    pm: Vec<Value>,
    /// Setup states its steps need
    setups: BTreeSet<String>,
    /// `SetupChange`s as JSON
    setup_changes: Vec<Value>,
    /// `Setupavoidancerule`: always `ls`
    avoid_setups: bool,
    /// A `Ranking` column says `Least Setuptime`: `ls` when its steps need setups
    least_setup: bool,
}

impl Group {
    /// The workbook's rule mapped to a built-in dispatcher.
    fn dispatch_rule(&self) -> &'static str {
        if self.avoid_setups || (self.least_setup && !self.setups.is_empty()) { "ls" } else { "fifo" }
    }
}

/// A `Setup_Matrix_*` sheet (per tool group, setup times from step to step)
/// against the group's setup changes: (cells compared, cells that differ).
/// A block starts at a row naming a tool group; the row with `Setup` in it
/// gives the columns' (to) states; each row below gives its (from) state in
/// the same column as `Setup` and the times to the right.
fn check_matrix(range: &Range<Data>, groups: &BTreeMap<String, Group>) -> (usize, usize) {
    let (mut cells, mut differ) = (0, 0);
    let mut group: Option<&Group> = None;
    let mut header: Option<(usize, Vec<Option<String>>)> = None;
    for row in range.rows() {
        let texts: Vec<Option<String>> = row.iter().map(text).collect();
        let first = texts.iter().flatten().next();
        if let Some(g) = first.and_then(|f| groups.get(f)) {
            (group, header) = (Some(g), None);
            continue;
        }
        let Some(g) = group else { continue };
        if let Some(at) = texts.iter().position(|t| t.as_deref() == Some("Setup")) {
            header = Some((at, texts[at + 1..].to_vec()));
            continue;
        }
        let Some((at, to)) = &header else { continue };
        let Some(from) = texts.get(*at).cloned().flatten() else { continue };
        for (k, cell) in row.iter().skip(at + 1).enumerate() {
            let (Some(v), Some(Some(to))) = (num(cell), to.get(k)) else { continue };
            let want = if *to == from {
                Some(0.0)
            } else {
                let time = |c: &&Value| c["to"] == json!(to);
                let changes = &g.setup_changes;
                changes
                    .iter()
                    .filter(time)
                    .find(|c| c["from"] == json!(from))
                    .or_else(|| changes.iter().filter(time).find(|c| c.get("from").is_none()))
                    .and_then(|c| c["setup_min"].as_f64())
            };
            cells += 1;
            differ += usize::from(want != Some(v));
        }
    }
    (cells, differ)
}

/// The `Setups` sheet: sequence-dependent setup times, given to every tool
/// group whose steps use the new (or the old) setup state.
fn read_setups(
    sheets: &BTreeMap<String, Range<Data>>,
    groups: &mut BTreeMap<String, Group>,
    notes: &mut Vec<String>,
) -> Result<(), String> {
    if let Some(range) = sheets.get("Setups") {
        let st = Table::new("Setups", range);
        let (mut read, mut campaigns, mut unused) = (0, 0, Vec::new());
        for row in &st.rows {
            let Some(to) = st.text(row, "NEW SETUP") else { continue };
            let Some(min) = st.minutes(row, "SETUP TIME", "ST UNITS")? else { continue };
            let from = st.text(row, "CURRENT SETUP");
            let mut change = json!({"to": to, "setup_min": min});
            let runs = st.num(row, "MINMAL NUMBER OF RUNS").filter(|&n| n >= 1.0).map(|n| n.round() as u32);
            if let Some(n) = runs.filter(|&n| n > 1) {
                change["min_runs"] = json!(n);
            }
            if let Some(f) = &from {
                change["from"] = json!(f);
            }
            let mut hit = false;
            for g in groups.values_mut() {
                if g.setups.contains(&to) || from.as_ref().is_some_and(|f| g.setups.contains(f)) {
                    g.setup_changes.push(change.clone());
                    hit = true;
                }
            }
            if hit {
                read += 1;
                campaigns += usize::from(runs.is_some_and(|n| n > 1));
            } else {
                unused.push(to);
            }
        }
        if read > 0 {
            notes.push(format!("{read} sequence-dependent setup times (sheet Setups)"));
        }
        if campaigns > 0 {
            notes.push(format!("{campaigns} setup campaigns (MINMAL NUMBER OF RUNS as min_runs)"));
        }
        if !unused.is_empty() {
            notes.push(format!("setups no step needs: {}", unused.join(", ")));
        }
    }
    for (name, range) in sheets.iter().filter(|(n, _)| n.starts_with("Setup_Matrix")) {
        let (cells, differ) = check_matrix(range, groups);
        if cells == 0 {
            notes.push(format!("setup matrix not read: {name}"));
        } else if differ == 0 {
            notes.push(format!("{name}: all {cells} setup times by step agree with the setup states' changes"));
        } else {
            notes.push(format!(
                "{name}: {differ} of {cells} setup times by step differ from the setup states' changes, which are used"
            ));
        }
    }
    Ok(())
}

/// Converts the sheets of a workbook; see the module docs.
fn convert(sheets: &BTreeMap<String, Range<Data>>) -> Result<Import, String> {
    let sheet = |name: &str| sheets.get(name).ok_or_else(|| format!("no sheet {name:?}"));
    let mut notes = Vec::new();

    // ---- tool groups
    let tg = Table::new("Toolgroups", sheet("Toolgroups")?);
    let mut groups: BTreeMap<String, Group> = BTreeMap::new();
    let mut group_order = Vec::new();
    let mut rules = BTreeMap::<String, usize>::new();
    for row in &tg.rows {
        let id = tg.need_text(row, "TOOLGROUP")?;
        let count = tg.need_num(row, "NUMBER OF TOOLS")?;
        let handling = tg.minutes(row, "LOADINGTIME", "LT UNITS")?.unwrap_or(0.0)
            + tg.minutes(row, "UNLOADINGTIME", "ULT UNITS")?.unwrap_or(0.0);
        let rule = tg.text(row, "DISPATCHING");
        let avoid_setups = rule.as_deref().is_some_and(|r| r.to_lowercase().contains("setupavoidance"));
        let least_setup = ["Ranking 1", "Ranking 2", "Ranking 3"]
            .iter()
            .any(|c| tg.text(row, c).is_some_and(|r| r.to_lowercase().contains("least setup")));
        if let Some(rule) = rule.filter(|_| !avoid_setups) {
            *rules.entry(rule).or_default() += 1;
        }
        let group = Group {
            area: tg.text(row, "AREA").unwrap_or_else(|| id.clone()),
            count: count.max(1.0) as u32,
            handling_min: handling,
            delay: tg.text(row, "TOOLGROUPLOCATION").is_some_and(|l| l.eq_ignore_ascii_case("delay")),
            downs: Vec::new(),
            pm: Vec::new(),
            setups: BTreeSet::new(),
            setup_changes: Vec::new(),
            avoid_setups,
            least_setup,
        };
        if groups.insert(id.clone(), group).is_none() {
            group_order.push(id);
        }
    }
    let avoiding = groups.values().filter(|g| g.avoid_setups).count();
    if avoiding > 0 {
        notes.push(format!("{avoiding} tool groups with Setupavoidancerule use ls (least setup)"));
    }

    // ---- breakdowns
    if let Some(range) = sheets.get("Breakdown") {
        let bd = Table::new("Breakdown", range);
        let mut other_dists = 0;
        for row in &bd.rows {
            let (Some(kind), Some(name)) = (bd.text(row, "DOWN EVENT VALID FOR TYPE"), bd.text(row, "TYPE NAME"))
            else {
                continue;
            };
            let mttf = bd.minutes(row, "MTTF", "MTTF UNITS")?;
            let mttr = bd.minutes(row, "MTTR", "MTTR UNITS")?;
            let (Some(mttf), Some(mttr)) = (mttf, mttr) else { continue };
            for dist in ["TTF DISTRIBUTION", "TTR DISTRIBUTION"] {
                if bd.text(row, dist).is_some_and(|d| !d.eq_ignore_ascii_case("exponential")) {
                    other_dists += 1;
                }
            }
            let by_area = kind.eq_ignore_ascii_case("area");
            let mut hit = false;
            for (id, g) in groups.iter_mut() {
                if (by_area && g.area == name) || (!by_area && *id == name) {
                    g.downs.push((1.0 / mttf, mttr));
                    hit = true;
                }
            }
            if !hit {
                notes.push(format!("breakdown {name:?} ({kind}) matches no tool group"));
            }
        }
        if other_dists > 0 {
            notes.push(format!("{other_dists} non-exponential breakdown distributions read as exponential"));
        }
    }

    // ---- preventive maintenance
    if let Some(range) = sheets.get("PM") {
        let pm = Table::new("PM", range);
        let (mut plans, mut skipped, mut random_pm) = (0, Vec::new(), 0);
        for row in &pm.rows {
            let (Some(kind), Some(name)) = (pm.text(row, "PM EVENT VALID FOR TYPE"), pm.text(row, "TYPE NAME")) else {
                continue;
            };
            let event = pm.text(row, "PM EVENT NAME").unwrap_or_else(|| name.clone());
            let Some(duration) = pm.minutes(row, "MEAN", "TTR UNITS")? else {
                skipped.push(event);
                continue;
            };
            let mut plan = json!({"name": event, "duration_h": duration / 60.0});
            let pm_type = pm.text(row, "PM TYPE").unwrap_or_default().to_lowercase();
            if pm_type.starts_with("time") {
                let Some(every) = pm.minutes(row, "MTBEFOREPM", "MTBPM UNITS")? else {
                    skipped.push(event);
                    continue;
                };
                if duration >= every {
                    skipped.push(event);
                    continue;
                }
                plan["every_h"] = json!(every / 60.0);
                if let Some(first) = pm.minutes(row, "FOA", "FOA UNITS")? {
                    plan["first_h"] = json!(first / 60.0);
                }
            } else {
                let unit = pm.text(row, "MTBPM UNITS").unwrap_or_default().to_lowercase();
                let per = match unit.trim_end_matches('s') {
                    "wafer" => 1.0,
                    "lot" => 25.0,
                    _ => {
                        skipped.push(event);
                        continue;
                    }
                };
                let Some(n) = pm.num(row, "MTBEFOREPM").filter(|&n| n * per >= 1.0) else {
                    skipped.push(event);
                    continue;
                };
                plan["every_wafers"] = json!((n * per).round() as u32);
            }
            // uniform durations: mean +/- offset, the longest still before the next PM
            let uniform = pm.text(row, "TTR DISTRIBUTION").is_some_and(|d| d.eq_ignore_ascii_case("uniform"));
            let every_min = plan.get("every_h").and_then(Value::as_f64).map_or(f64::INFINITY, |h| h * 60.0);
            if let Some(o) = pm.minutes(row, "OFFSET", "TTR UNITS")?.filter(|&o| o > 0.0) {
                if uniform && o < duration && duration + o < every_min {
                    plan["duration_offset_h"] = json!(o / 60.0);
                    random_pm += 1;
                }
            }
            let by_area = kind.eq_ignore_ascii_case("area");
            let mut hit = false;
            for (id, g) in groups.iter_mut() {
                if (by_area && g.area == name) || (!by_area && *id == name) {
                    g.pm.push(plan.clone());
                    hit = true;
                }
            }
            if hit {
                plans += 1;
            } else {
                notes.push(format!("preventive maintenance {name:?} ({kind}) matches no tool group"));
            }
        }
        if plans > 0 {
            notes.push(format!(
                "{plans} preventive maintenance plans (sheet PM; {random_pm} with uniform durations), \
                 counters in lots at 25 wafers per lot"
            ));
        }
        if !skipped.is_empty() {
            notes.push(format!("preventive maintenance events not read: {}", skipped.join(", ")));
        }
    }

    // ---- lot releases (needed first: wafers per lot of each route)
    let lr = Table::new("Lotrelease", sheet("Lotrelease")?);
    let eng = engineering_lots(sheets);
    let mut lot_size: HashMap<String, f64> = HashMap::new();
    for row in &lr.rows {
        let route = lr.text(row, "ROUTE NAME");
        let listed = lr.text(row, "LOT NAME/TYPE").and_then(|t| eng.get(&t)).map(|e| e.wafers.round());
        if let (Some(route), Some(n)) = (route, lr.num(row, "WAFERS PER LOT").or(listed)) {
            lot_size.entry(route).or_insert(n);
        }
    }

    // ---- routes
    let mut routes = Vec::new();
    let mut raw_min: HashMap<String, f64> = HashMap::new();
    let (mut setups, mut always, mut ltl, mut offsets, mut sampled) = (0, 0, 0, 0, 0);
    let (mut other_dists, mut random_setups) = (0, 0);
    let (mut rework, mut cqt, mut cqt_at_end, mut per_wafer) = (0, 0, 0, 0);
    let mut unread: Vec<String> = Vec::new();
    for (name, range) in sheets.iter().filter(|(n, _)| n.starts_with("Route")) {
        let rt = Table::new(name, range);
        let mut route_id: Option<String> = None;
        let mut steps = Vec::new();
        // the workbook's step of each step, rework (step, back to, probability)
        // and critical queue times (step, other step, minutes)
        let (mut names, mut reworks, mut windows, mut ltls) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        for row in &rt.rows {
            let rid = rt.need_text(row, "ROUTE")?;
            let route = route_id.get_or_insert_with(|| rid.clone());
            if *route != rid {
                return Err(format!("sheet {name}: several routes ({route}, {rid})"));
            }
            let step = rt.need_text(row, "STEP")?;
            let group_id = rt.need_text(row, "TOOLGROUP")?;
            let group = groups
                .get(&group_id)
                .ok_or_else(|| format!("sheet {name}: step {step}: unknown tool group {group_id}"))?;
            let n = lot_size.get(&rid).copied().unwrap_or(25.0);
            let mean =
                rt.minutes(row, "MEAN", "PT UNITS")?.ok_or_else(|| format!("sheet {name}: step {step}: no MEAN"))?;
            let unit = rt.text(row, "PROCESSING UNIT").unwrap_or_else(|| "Lot".into()).to_lowercase();
            let cascade = rt.minutes(row, "CASCADING INTERVAL", "C UNITS")?;
            let (time, batch) = match unit.as_str() {
                "wafer" => (cascade.map_or(n * mean, |ci| mean + (n - 1.0) * ci), 1),
                "batch" => (mean, rt.num(row, "BATCH MAXIMUM").map_or(1, |max| ((max / n).floor() as u32).max(1))),
                _ => (mean, 1),
            };
            // uniform mean +/- offset; per job, so wafer-by-wafer offsets scale like the mean
            let dist = rt.text(row, "PROCESSINGTIME DISTRIBUTION").unwrap_or_default().to_lowercase();
            let offset = match rt.minutes(row, "OFFSET", "PT UNITS")?.filter(|&o| o > 0.0) {
                Some(o) if dist == "uniform" || dist.is_empty() => {
                    offsets += 1;
                    if unit == "wafer" && cascade.is_none() { n * o } else { o }
                }
                Some(_) if dist != "constant" => {
                    other_dists += 1;
                    0.0
                }
                _ => 0.0,
            };
            random_setups +=
                usize::from(rt.text(row, "SETUP DISTRIBUTION").is_some_and(|d| !d.eq_ignore_ascii_case("constant")));
            let share = match rt.num(row, "PROCESSING PROBABILITY IN % (SAMPLING)") {
                Some(p) if p < 100.0 && p > 0.0 => {
                    sampled += 1;
                    p / 100.0
                }
                _ => 1.0,
            };
            if let Some(p) = rt.num(row, "REWORK PROBABILITY IN %").filter(|&p| p > 0.0) {
                match rt.text(row, "STEP FOR REWORK").filter(|_| p < 100.0) {
                    Some(to) => reworks.push((steps.len(), to, p / 100.0)),
                    None => unread.push(format!("{rid} {step} rework")),
                }
                per_wafer += usize::from(rt.text(row, "R UNIT").is_some_and(|u| !u.eq_ignore_ascii_case("lot")));
            }
            if let Some(min) = rt.minutes(row, "CQT", "CQTUNITS")? {
                match rt.text(row, "STEP FOR CRITICAL QUEUE TIME").filter(|_| min > 0.0) {
                    Some(other) => windows.push((steps.len(), other, min)),
                    None => unread.push(format!("{rid} {step} critical queue time")),
                }
            }
            if let Some(to) = rt.text(row, "STEP FOR LTL DEDICATION") {
                ltls.push((steps.len(), to));
            }
            let id = match step.parse::<u32>() {
                Ok(k) => format!("{rid}-{k:03}"),
                Err(_) => format!("{rid}-{step}"),
            };
            let mut s = json!({
                "id": id,
                "name": rt.text(row, "STEP DESCRIPTION").unwrap_or_else(|| step.clone()),
                "tool_group": group_id,
                "process_time_min": time + group.handling_min,
                "batch_size_lots": batch,
            });
            if share < 1.0 {
                s["sampling_probability"] = json!(share);
            }
            if offset > 0.0 && offset < time + group.handling_min {
                s["process_time_offset_min"] = json!(offset);
            }
            if let Some(setup) = rt.text(row, "SETUP") {
                setups += 1;
                s["setup"] = json!(setup);
                if let Some(min) = rt.minutes(row, "SETUP TIME", "ST UNITS")?.filter(|&m| m > 0.0) {
                    s["setup_min"] = json!(min);
                }
                if rt.text(row, "WHEN").is_some_and(|w| w.eq_ignore_ascii_case("always")) {
                    s["setup_always"] = json!(true);
                    always += 1;
                }
                groups.get_mut(&group_id).expect("checked above").setups.insert(setup);
            }
            names.push(step);
            steps.push(s);
        }
        let Some(rid) = route_id else { continue };
        let index = |name: &str| names.iter().position(|n| n == name);
        for (k, to, p) in reworks {
            match index(&to) {
                Some(j) if j <= k => {
                    steps[k]["rework_probability"] = json!(p);
                    steps[k]["rework_to"] = steps[j]["id"].clone();
                    rework += 1;
                }
                _ => unread.push(format!("{rid} {} rework to {to}", names[k])),
            }
        }
        // given at the later step (pointing back) or at the earlier one (forward,
        // as in the published workbooks): the later step runs on the earlier's tool
        for (k, to) in ltls {
            let pair = index(&to)
                .filter(|&j| j != k && steps[j]["tool_group"] == steps[k]["tool_group"])
                .map(|j| (j.min(k), j.max(k)));
            match pair {
                Some((first, later)) if steps[later].get("dedicated_to").is_none() => {
                    steps[later]["dedicated_to"] = steps[first]["id"].clone();
                    ltl += 1;
                }
                Some((first, later)) if steps[later]["dedicated_to"] == steps[first]["id"] => {}
                _ => unread.push(format!("{rid} {} LTL dedication to {to}", names[k])),
            }
        }
        for (k, other, min) in windows {
            // given at the start step (pointing forward) or at the end step (back)
            let (start, end) = match index(&other) {
                Some(j) if j > k => (k, j),
                Some(j) if j < k => (j, k),
                _ => {
                    unread.push(format!("{rid} {} critical queue time to {other}", names[k]));
                    continue;
                }
            };
            if steps[start].get("queue_time_limit").is_some() {
                unread.push(format!("{rid} {} second critical queue time", names[start]));
                continue;
            }
            steps[start]["queue_time_limit"] = json!({"to_step": steps[end]["id"].clone(), "max_min": min});
            cqt += 1;
            cqt_at_end += usize::from(start != k);
        }
        let expected = |s: &Value| {
            s["process_time_min"].as_f64().unwrap_or(0.0)
                * s.get("sampling_probability").and_then(Value::as_f64).unwrap_or(1.0)
        };
        let raw: f64 = steps.iter().map(expected).sum();
        raw_min.insert(rid.clone(), raw);
        routes.push(json!({"id": rid, "steps": steps}));
    }
    if routes.is_empty() {
        return Err("no Route_* sheets".into());
    }
    if offsets > 0 {
        notes.push(format!(
            "{offsets} steps with uniform process times (process_time_offset_min: one draw per job, \
             offsets per wafer times the wafers)"
        ));
    }
    if other_dists > 0 {
        notes.push(format!("{other_dists} steps with other process time distributions run at the mean"));
    }
    if random_setups > 0 {
        notes.push(format!("{random_setups} steps with random setup times use the mean"));
    }
    if sampled > 0 {
        notes.push(format!("{sampled} sampled steps (sampling_probability)"));
    }
    if setups > 0 {
        notes.push(format!(
            "{setups} steps need setups ({always} before every job, WHEN = always); setup times at their mean"
        ));
    }
    read_setups(sheets, &mut groups, &mut notes)?;
    if rework > 0 {
        notes.push(format!(
            "{rework} steps with rework (REWORK PROBABILITY, back to STEP FOR REWORK){}",
            if per_wafer > 0 { format!("; {per_wafer} given per wafer, read per lot") } else { String::new() }
        ));
    }
    if cqt > 0 {
        notes.push(format!(
            "{cqt} critical queue times (STEP FOR CRITICAL QUEUE TIME, CQT; {cqt_at_end} given at their end step): \
             from track-out to track-in, violations are counted, lots are neither scrapped nor reworked"
        ));
    }
    if !unread.is_empty() {
        notes.push(format!("not read (step not found, or rework not back, or 100 %): {}", unread.join(", ")));
    }
    if ltl > 0 {
        notes.push(format!("{ltl} steps with LTL dedication (STEP FOR LTL DEDICATION as dedicated_to)"));
    }

    // ---- products, one per lot type
    let mut products = Vec::new();
    let (mut prioritized, mut super_hot, mut other_release, mut exponential) = (0, 0, 0, 0);
    let (mut engineering, mut unreleased) = (Vec::new(), Vec::new());
    for row in &lr.rows {
        let route = lr.need_text(row, "ROUTE NAME")?;
        let Some(&raw) = raw_min.get(&route) else {
            return Err(format!("sheet Lotrelease: unknown route {route}"));
        };
        let lot_type = lr.text(row, "LOT NAME/TYPE");
        let listed = lot_type.as_ref().and_then(|t| eng.get(t));
        let (wafers, interval) = match (lr.minutes(row, "RELEASE INTERVAL", "R UNITS")?, listed) {
            (Some(interval), _) => (lr.num(row, "WAFERS PER LOT").unwrap_or(25.0), interval),
            // engineering lots: listed one by one on their own sheet
            (None, Some(e)) if e.lots >= 2 && e.last > e.first => {
                engineering.push(format!(
                    "{} ({} lots over {:.0} days, {:.2} wafers a lot)",
                    lot_type.as_deref().unwrap_or(""),
                    e.lots,
                    e.last - e.first,
                    e.wafers
                ));
                (e.wafers.round().max(1.0), (e.last - e.first) * 24.0 * 60.0 / (e.lots - 1) as f64)
            }
            (None, _) => {
                unreleased.push(lot_type.unwrap_or_else(|| route.clone()));
                continue;
            }
        };
        let per_release = lr.num(row, "LOTS PER RELEASE").unwrap_or(1.0);
        let product = lr.text(row, "PRODUCT NAME").unwrap_or_else(|| route.clone());
        let mut id = lr.text(row, "LOT NAME/TYPE").unwrap_or_else(|| product.clone());
        if products.iter().any(|p: &Value| p["id"] == id.as_str()) {
            id = format!("{id}-{}", products.len() + 1);
        }
        let mut p = json!({
            "id": id,
            "name": product,
            "route_id": route,
            "wafer_starts_per_month": wafers * per_release * MINUTES_PER_MONTH / interval,
            "lot_size": wafers.round() as u32,
        });
        let dates = (lr.num(row, "START DATE"), lr.num(row, "DUE DATE"));
        let days = match (dates, listed) {
            ((Some(start), Some(due)), _) => Some(due - start),
            (_, Some(e)) => e.allowance_days,
            _ => None,
        };
        if let Some(days) = days {
            let allowance = days * 24.0 * 60.0;
            if allowance > 0.0 && raw > 0.0 {
                p["due_flow_factor"] = json!(allowance / raw);
            }
        }
        if let Some(priority) = lr.num(row, "PRIORITY").filter(|&x| x > 0.0) {
            p["priority"] = json!(priority.round() as u32);
            prioritized += 1;
        }
        if lr.text(row, "SUPERHOTLOT").is_some_and(|s| s.eq_ignore_ascii_case("yes")) {
            p["super_hot"] = json!(true);
            super_hot += 1;
        }
        match lr.text(row, "RELEASE DISTRIBUTION").map(|d| d.to_lowercase()).as_deref() {
            Some("exponential") => {
                p["release_dist"] = json!("exponential");
                exponential += 1;
            }
            Some("constant") | None => {}
            Some(_) => other_release += 1,
        }
        products.push(p);
    }
    if prioritized + super_hot > 0 {
        notes.push(format!(
            "lot priorities from PRIORITY ({prioritized} lot types) and {super_hot} super hot lot types: \
             dispatched first in every group, whatever its rule; a super hot lot holds a tool at its next step from its move there (from its track-in with `run --reserve-ahead`, SMT2020's reservation)"
        ));
    }
    if exponential > 0 {
        notes.push(format!("{exponential} lot types released at exponential intervals"));
    }
    if !engineering.is_empty() {
        notes.push(format!(
            "engineering lots released at a constant interval with their mean wafers a lot (the listed lots themselves are not modelled): {}",
            engineering.join(", ")
        ));
    }
    if !unreleased.is_empty() {
        notes.push(format!("lot types without a release interval, not released: {}", unreleased.join(", ")));
    }
    if other_release > 0 {
        notes.push(format!("{other_release} lot types with other random release intervals are released at the mean"));
    }

    // ---- what else is in the workbook
    if let Some(range) = sheets.get("Transport") {
        let t = Table::new("Transport", range);
        if let Some(row) = t.rows.first() {
            if let Some(mean) = t.minutes(row, "MEAN", "TT UNITS")? {
                let offset = t.minutes(row, "OFFSET", "TT UNITS")?.unwrap_or(0.0);
                notes.push(format!(
                    "transport times come from the AMHS model; SMT2020's are {mean} +/- {offset} min (run --transport-min {mean} --transport-offset {offset}: Scenario.transport_min, transport_offset_min)"
                ));
            }
        }
    }

    // known only once the routes are read: which groups have setups
    let ranked = groups.values().filter(|g| !g.avoid_setups && g.dispatch_rule() == "ls").count();
    if ranked > 0 {
        notes.push(format!(
            "{ranked} tool groups with setups and a Least Setuptime ranking use ls (priority, least setup, FIFO)"
        ));
    }
    if !rules.is_empty() {
        let list: Vec<String> = rules.iter().map(|(r, n)| format!("{r} ({n})")).collect();
        notes.push(format!(
            "dispatching rules not modelled, tool groups without setups use fifo: {}; set dispatch_rule (e.g. cr) to change",
            list.join(", ")
        ));
    }

    // ---- equipment and tool groups
    let mut equipment = Vec::new();
    let mut tool_groups = Vec::new();
    let mut tools = 0u32;
    let mut length = 0f64;
    for id in &group_order {
        let g = &groups[id];
        let (w, d) = if g.delay { DELAY_FOOTPRINT_M } else { TOOL_FOOTPRINT_M };
        let mut eq = json!({"id": id, "name": g.area, "footprint_m": [w, d]});
        if !g.downs.is_empty() {
            let rate: f64 = g.downs.iter().map(|(r, _)| r).sum();
            let mttr = g.downs.iter().map(|(r, m)| r * m).sum::<f64>() / rate;
            eq["mtbf_h"] = json!(1.0 / rate / 60.0);
            eq["mttr_h"] = json!(mttr / 60.0);
            eq["failure_dist"] = json!("exponential");
            eq["repair_dist"] = json!("exponential");
        }
        if !g.pm.is_empty() {
            eq["pm"] = json!(g.pm);
        }
        if !g.setup_changes.is_empty() {
            eq["setup_changes"] = json!(g.setup_changes);
        }
        equipment.push(eq);
        tool_groups.push(json!({"id": id, "equipment_type": id, "count": g.count, "dispatch_rule": g.dispatch_rule()}));
        tools += g.count;
        // bay-grid: two facing rows of tools 3 m deep in a 6 m bay
        length = length.max(f64::from(g.count.div_ceil(2)) * (w + 1.0) + 1.0);
    }
    let site = json!({
        "id": "smt2020",
        "cleanroom_width_m": (group_order.len() as f64 * 9.0).max(9.0),
        "cleanroom_length_m": length.max(10.0),
        "bay_width_m": 6.0,
        "aisle_width_m": 3.0,
    });
    notes.insert(
        0,
        format!(
            "{} tool groups, {tools} tools, {} routes, {} lot types",
            group_order.len(),
            routes.len(),
            products.len()
        ),
    );

    Ok(Import {
        spec: json!({
            "products": products,
            "site": site,
            "routes": routes,
            "equipment": equipment,
            "tool_groups": tool_groups,
        }),
        notes,
    })
}
