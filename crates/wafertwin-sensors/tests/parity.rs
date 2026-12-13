//! wafertwin-sensors against the Python reference: identical CSV bytes and alarm
//! events (frozen fixtures, tag `python-reference-final`), plus the behaviour
//! checks of tests/test_recipes_settings.py and tests/test_failures_sensors.py.

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::OnceLock;

use serde::de::DeserializeOwned;
use serde_json::Value;
use sha2::{Digest, Sha256};
use wafertwin_core::*;
use wafertwin_sensors::*;
use wafertwin_sim::{SimInput, run};

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn read(path: PathBuf) -> Value {
    serde_json::from_str(&std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))).unwrap()
}

fn list<T: DeserializeOwned + Validate>(v: &Value) -> Vec<T> {
    v.as_array().map_or(&[][..], Vec::as_slice).iter().map(|x| from_value(x.clone()).unwrap()).collect()
}

fn by_id<T, F: Fn(&T) -> String>(items: Vec<T>, id: F) -> BTreeMap<String, T> {
    items.into_iter().map(|x| (id(&x), x)).collect()
}

struct World {
    products: Vec<ProductSpec>,
    routes_in_order: Vec<Route>,
    routes: BTreeMap<String, Route>,
    equipment: BTreeMap<String, EquipmentType>,
    custom: BTreeMap<String, EquipmentType>,
    recipes: BTreeMap<String, Recipe>,
    settings: Vec<ToolSetting>,
    extra_settings: Vec<ToolSetting>,
    groups: Vec<ToolGroup>,
    layout: Layout,
    amhs: AmhsGraph,
    fixture: Value,
}

fn world() -> &'static World {
    static W: OnceLock<World> = OnceLock::new();
    W.get_or_init(|| {
        let spec = read(root().join("examples/minifab/fabspec.json"));
        let fixture = read(root().join("crates/wafertwin-sensors/tests/fixtures/python.json"));
        let routes_in_order: Vec<Route> = list(&spec["routes"]);
        World {
            products: list(&spec["products"]),
            routes: by_id(routes_in_order.clone(), |r: &Route| r.id.clone()),
            routes_in_order,
            equipment: by_id(list(&spec["equipment"]), |e: &EquipmentType| e.id.clone()),
            custom: fixture["custom_equipment"]
                .as_object()
                .unwrap()
                .iter()
                .map(|(k, v)| (k.clone(), from_value(v.clone()).unwrap()))
                .collect(),
            recipes: by_id(list(&spec["recipes"]), |r: &Recipe| r.id.clone()),
            settings: list(&spec["tool_settings"]),
            extra_settings: list(&fixture["extra_settings"]),
            groups: list(&fixture["groups"]),
            layout: from_value(fixture["layout"].clone()).unwrap(),
            amhs: from_value(fixture["amhs"].clone()).unwrap(),
            fixture,
        }
    })
}

impl World {
    fn context(&self, name: &str) -> Context {
        let mut settings = self.settings.clone();
        match name {
            "none" => return Context::default(),
            "full" => {}
            "extra" => settings.extend(self.extra_settings.iter().cloned()),
            other => panic!("unknown context {other}"),
        }
        Context::new(&self.routes_in_order, self.recipes.clone(), settings)
    }

    fn groups_with(&self, rule: &Value) -> Vec<ToolGroup> {
        let mut gs = self.groups.clone();
        if let Some(rule) = rule.as_str() {
            gs.iter_mut().for_each(|g| g.dispatch_rule = rule.into());
        }
        gs
    }

    /// The events of one of the sim fixture's runs (wafertwin-sim matches Python on them).
    fn events(&self, sim_run: &str) -> Vec<SimEvent> {
        let r = &self.fixture["sim_runs"][sim_run];
        let scenario: Scenario = from_value(r["scenario"].clone()).unwrap();
        let groups = self.groups_with(&r["dispatch_rule"]);
        let mut registry = Registry::new();
        wafertwin_sim::dispatch::register(&mut registry);
        let input = {
            let mut v = SimInput::new(&self.products, &self.routes, &groups, &self.layout, &scenario, &self.equipment);
            v.amhs = Some(&self.amhs);
            v
        };
        run(input, &registry).unwrap()
    }

    fn tools(&self) -> BTreeMap<String, &EquipmentType> {
        tool_equipment(&self.layout, &self.groups, &self.equipment)
    }
}

fn sha(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

fn jsonl(events: &[SimEvent]) -> String {
    events.iter().map(|e| serde_json::to_string(e).unwrap() + "\n").collect()
}

/// On a mismatch, point at the first differing line of Python's full output.
fn explain(name: &str, ours: &str) -> String {
    let theirs = root().join(format!("target/parity/{name}"));
    let mine = root().join(format!("target/parity/{name}.rust"));
    let _ = std::fs::write(&mine, ours);
    match std::fs::read_to_string(&theirs) {
        Ok(py) => match py.lines().zip(ours.lines()).enumerate().find(|(_, (a, b))| a != b) {
            Some((i, (a, b))) => format!("line {}:\n  python: {a}\n  rust:   {b}", i + 1),
            None => format!("line counts differ: python {}, rust {}", py.lines().count(), ours.lines().count()),
        },
        Err(_) => format!("run dump_fixtures.py at tag python-reference-final for {}", theirs.display()),
    }
}

#[test]
fn csv_and_alarms_match_python() {
    let w = world();
    let mut events: HashMap<String, Vec<SimEvent>> = HashMap::new();
    for case in w.fixture["runs"].as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        let sim_run = case["sim_run"].as_str().unwrap();
        let events = events.entry(sim_run.into()).or_insert_with(|| w.events(sim_run));
        let s = &case["sampling"];
        let sampling = {
            let mut v = Sampling::default();
            v.period_min = s["period_min"].as_f64().unwrap();
            v.seed = s["seed"].as_u64().unwrap();
            v.start_min = s["start_min"].as_f64().unwrap_or(0.0);
            v.end_min = s["end_min"].as_f64();
            v
        };
        let equipment = if case["equipment"] == "custom" { &w.custom } else { &w.equipment };
        let tools = tool_equipment(&w.layout, &w.groups, equipment);
        let ctx = w.context(case["context"].as_str().unwrap());

        let mut csv = Vec::new();
        let (n, alarms) = write_csv_to(&mut csv, events, &tools, &sampling, &ctx).unwrap();
        assert_eq!(n as u64, case["rows"].as_u64().unwrap(), "{name}: rows");
        if sha(&csv) != case["sha256"] {
            panic!(
                "{name}: CSV differs, {}",
                explain(&format!("sensors-{name}.csv"), &String::from_utf8(csv).unwrap())
            );
        }
        assert_eq!(alarms.len() as u64, case["alarms"].as_u64().unwrap(), "{name}: alarms");
        let text = jsonl(&alarms);
        if sha(text.as_bytes()) != case["alarms_sha256"] {
            panic!("{name}: alarms differ, {}", explain(&format!("sensors-{name}-alarms.jsonl"), &text));
        }
    }
}

#[test]
fn templates_match_python() {
    let fx = &world().fixture["templates"];
    let names: Vec<&str> = fx.as_object().unwrap().keys().map(String::as_str).collect();
    assert_eq!(names, templates::NAMES); // serde_json keeps keys sorted
    for name in templates::NAMES {
        let ours = serde_json::to_value(templates::template(name).unwrap()).unwrap();
        assert_eq!(ours, fx[name], "template {name}");
    }
    assert!(templates::template("nope").is_none());
}

#[test]
fn catalog_tools_and_check_match_python() {
    let w = world();
    let tools = w.tools();
    let ids: BTreeMap<&str, &str> = tools.iter().map(|(k, v)| (k.as_str(), v.id.as_str())).collect();
    let want: BTreeMap<&str, &str> =
        w.fixture["tools"].as_object().unwrap().iter().map(|(k, v)| (k.as_str(), v.as_str().unwrap())).collect();
    assert_eq!(ids, want);
    for (seed, rows) in w.fixture["catalog"].as_object().unwrap() {
        let ours = serde_json::to_value(sensor_catalog(&tools, seed.parse().unwrap()).unwrap()).unwrap();
        assert_eq!(&ours, rows, "catalog seed {seed}");
    }
    let issues = check(&w.context("full"), &w.equipment, tools.keys().map(String::as_str)).unwrap();
    assert_eq!(serde_json::to_value(issues).unwrap(), w.fixture["check_full"]);
}

// ------------------------------------------- behaviour (tests/test_*.py)

fn mean(rows: &[SensorReading], pred: impl Fn(&SensorReading) -> bool) -> f64 {
    let v: Vec<f64> = rows.iter().filter(|r| pred(r)).map(|r| r.value).collect();
    assert!(!v.is_empty(), "no readings");
    v.iter().sum::<f64>() / v.len() as f64
}

fn no_failure_run() -> &'static Vec<SimEvent> {
    static E: OnceLock<Vec<SimEvent>> = OnceLock::new();
    E.get_or_init(|| world().events("no-failures-6d"))
}

#[test]
fn recipe_phases_set_sensor_values() {
    let w = world();
    let tools = w.tools();
    let etch: BTreeMap<String, &EquipmentType> = tools.into_iter().filter(|(k, _)| k.starts_with("ETCH")).collect();
    let sampling = {
        let mut v = Sampling::default();
        v.period_min = 0.2;
        v.end_min = Some(24.0 * 60.0);
        v
    };
    let (rows, _) = readings(no_failure_run(), &etch, &sampling, &w.context("full")).unwrap();
    let phase = |sensor: &'static str, recipe: &'static str, phase: &'static str| {
        mean(&rows, move |r| {
            r.sensor_id == sensor && r.recipe_id.as_deref() == Some(recipe) && r.phase.as_deref() == Some(phase)
        })
    };
    assert!((phase("rf_forward", "ETCH-POLY", "main_etch") / 1500.0 - 1.0).abs() < 0.05);
    assert!((phase("rf_forward", "ETCH-OXIDE", "main_etch") / 2200.0 - 1.0).abs() < 0.05);
    assert!((phase("chamber_pressure", "ETCH-POLY", "over_etch") - 45.0).abs() < 2.5);
    assert!(rows.iter().filter(|r| r.state == "IDLE").all(|r| r.recipe_id.is_none()));
}

#[test]
fn tool_setting_applies_from_its_hour() {
    let w = world();
    let tools = w.tools();
    let one: BTreeMap<String, &EquipmentType> = tools.into_iter().filter(|(k, _)| k == "ETCH-03").collect();
    let sampling = {
        let mut v = Sampling::default();
        v.period_min = 0.2;
        v
    };
    let (rows, _) = readings(no_failure_run(), &one, &sampling, &w.context("full")).unwrap();
    let main: Vec<&SensorReading> =
        rows.iter().filter(|r| r.sensor_id == "rf_forward" && r.phase.as_deref() == Some("main_etch")).collect();
    let ratio = |early: bool| {
        let rs: Vec<_> = main.iter().filter(|r| (r.t < 96.0 * 60.0) == early).collect();
        let v: f64 = rs.iter().map(|r| r.value).sum();
        let t: f64 = rs.iter().map(|r| r.target.unwrap()).sum();
        v / t
    };
    assert!((ratio(false) / ratio(true) / 1.02 - 1.0).abs() < 0.005); // RF generator replaced at hour 96
}

#[test]
fn tools_of_one_type_differ_but_are_reproducible() {
    let tools = world().tools();
    let cat = sensor_catalog(&tools, 1).unwrap();
    let offset =
        |tool: &str| cat.iter().find(|r| r.tool_id == tool && r.sensor_id == "chamber_pressure").unwrap().tool_offset;
    assert_ne!(offset("ETCH-01"), offset("ETCH-02"));
    assert_eq!(cat, sensor_catalog(&tools, 1).unwrap());
}

#[test]
fn readings_follow_state_drift_and_label() {
    let w = world();
    let events = w.events("seed3-10d");
    let tools = w.tools();
    let sampling = {
        let mut v = Sampling::default();
        v.period_min = 10.0;
        v.seed = 2;
        v
    };
    let (rows, alarms) = readings(&events, &tools, &sampling, &Context::default()).unwrap();
    let horizon = events.iter().map(|e| e.t).fold(0.0, f64::max);
    let sensors: usize = tools.values().map(|eq| sensors_for(Some(eq)).unwrap().len()).sum();
    assert_eq!(rows.len(), sensors * ((horizon / 10.0).floor() as usize + 1));

    let mut fail_t: HashMap<&str, Vec<f64>> = HashMap::new();
    for e in events.iter().filter(|e| e.kind == EventKind::Failure) {
        fail_t.entry(e.tool_id.as_deref().unwrap()).or_default().push(e.t);
    }
    let next = |tool: &str, t: f64| fail_t.get(tool).and_then(|v| v.iter().copied().find(|&f| f >= t));
    for r in rows.iter().step_by((rows.len() / 500).max(1)) {
        match (r.minutes_to_failure, next(&r.tool_id, r.t)) {
            (Some(m), Some(f)) => assert!((m - (f - r.t)).abs() < 1e-3),
            (None, None) => {}
            other => panic!("{}@{}: {other:?}", r.tool_id, r.t),
        }
    }
    // alarms are mostly failure precursors; tool-to-tool offsets give a few false alarms
    assert!(!alarms.is_empty());
    let in_window = alarms
        .iter()
        .filter(|a| {
            let tool = a.tool_id.as_deref().unwrap();
            let window = tools[tool].degradation_window_h * 60.0;
            next(tool, a.t).is_some_and(|f| f - a.t <= window)
        })
        .count();
    assert!(in_window as f64 / alarms.len() as f64 >= 0.8);
}

#[test]
fn template_merge_and_override() {
    let mut eq: EquipmentType = from_value(serde_json::json!({
        "id": "X", "name": "x", "footprint_m": [1, 1], "sensor_template": "etch",
        "sensors": [{"id": "rf_forward", "name": "RF fwd", "unit": "W", "level": {"PROD": 2000}}]
    }))
    .unwrap();
    let specs = sensors_for(Some(&eq)).unwrap();
    let rf = specs.iter().find(|s| s.id == "rf_forward").unwrap();
    assert_eq!(rf.level["PROD"], 2000.0);
    assert_eq!(specs.iter().position(|s| s.id == "rf_forward"), Some(1)); // keeps the template's position
    assert!(specs.iter().any(|s| s.id == "rf_reflected"));
    eq.sensor_template = Some("nope".into());
    assert!(matches!(sensors_for(Some(&eq)), Err(SensorError::UnknownTemplate { .. })));
    assert!(sensors_for(None).unwrap().is_empty());
}

fn toy() -> (EquipmentType, Recipe, Step, Vec<SimEvent>) {
    let eq: EquipmentType = from_value(serde_json::json!({
        "id": "T", "name": "toy", "footprint_m": [1, 1],
        "sensors": [{"id": "p", "name": "p", "unit": "u", "level": {"IDLE": 0, "PROD": 10}, "time_constant_min": 5}]
    }))
    .unwrap();
    let recipe: Recipe = from_value(serde_json::json!({
        "id": "R", "equipment_type": "T", "phases": [{"name": "a", "duration": 1, "setpoints": {"p": 100}}]
    }))
    .unwrap();
    let step: Step = from_value(serde_json::json!({
        "id": "S", "name": "s", "tool_group": "T", "process_time_min": 60, "recipe_id": "R"
    }))
    .unwrap();
    let ev = |t: f64, kind: EventKind, state: Option<&str>, lot: bool| {
        let mut e = SimEvent::new(t, kind);
        e.tool_id = Some("T-01".into());
        e.state = state.map(Into::into);
        if lot {
            e.lot_id = Some("L".into());
            e.step_id = Some("S".into());
        }
        e
    };
    let events = vec![
        ev(0.0, EventKind::ToolState, Some("IDLE"), false),
        ev(10.0, EventKind::ToolState, Some("PROD"), false),
        ev(10.0, EventKind::TrackIn, None, true),
        ev(70.0, EventKind::TrackOut, None, true),
        ev(70.0, EventKind::ToolState, Some("IDLE"), false),
        ev(100.0, EventKind::ToolState, Some("IDLE"), false),
    ];
    (eq, recipe, step, events)
}

fn toy_values(eq: &EquipmentType, ctx: &Context, events: &[SimEvent]) -> HashMap<u64, f64> {
    let tools = BTreeMap::from([("T-01".to_string(), eq)]);
    let sampling = {
        let mut v = Sampling::default();
        v.period_min = 5.0;
        v
    };
    let (rows, _) = readings(events, &tools, &sampling, ctx).unwrap();
    rows.iter().map(|r| (r.t as u64, r.value)).collect()
}

fn toy_context(recipe: &Recipe, step: &Step, settings: Vec<ToolSetting>) -> Context {
    Context {
        steps: BTreeMap::from([("S".into(), step.clone())]),
        recipes: BTreeMap::from([("R".into(), recipe.clone())]),
        settings,
    }
}

#[test]
fn first_order_response() {
    let (eq, recipe, step, events) = toy();
    let v = toy_values(&eq, &toy_context(&recipe, &step, vec![]), &events);
    assert!(v[&10] < 100.0 * 0.7); // one sample (5 min = 1 tau) after the setpoint jumped: about 63 %
    assert!((v[&40] - 100.0).abs() < 1.0); // settled
    assert!(v[&75] > 0.0); // still falling after the step ended
}

#[test]
fn setting_history() {
    let (mut eq, recipe, step, events) = toy();
    eq.sensors[0].time_constant_min = 0.0;
    let setting: ToolSetting =
        from_value(serde_json::json!({"tool_id": "T-01", "from_h": 0.5, "offsets": {"p": 7}})).unwrap();
    let v = toy_values(&eq, &toy_context(&recipe, &step, vec![setting]), &events);
    assert_eq!((v[&25], v[&30]), (100.0, 107.0));
}

#[test]
fn check_reports_bad_references() {
    let (eq, mut recipe, mut step, _) = toy();
    step.recipe_id = Some("nope".into());
    recipe.phases[0].setpoints = BTreeMap::from([("zz".into(), 1.0)]);
    let equipment = BTreeMap::from([("T".to_string(), eq)]);
    let issues = check(&toy_context(&recipe, &step, vec![]), &equipment, ["T-01"]).unwrap();
    assert!(issues.iter().any(|i| i.contains("unknown recipe")), "{issues:?}");
    assert!(issues.iter().any(|i| i.contains("no sensor zz")), "{issues:?}");
}

#[test]
fn period_must_be_positive() {
    let (eq, ..) = toy();
    let tools = BTreeMap::from([("T-01".to_string(), &eq)]);
    for p in [0.0, -1.0, f64::NAN] {
        let sampling = {
            let mut v = Sampling::default();
            v.period_min = p;
            v
        };
        assert!(matches!(readings(&[], &tools, &sampling, &Context::default()), Err(SensorError::Period(_))));
    }
}
