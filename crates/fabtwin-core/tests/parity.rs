//! Parity with the Python reference implementation (ADR 0004).
//!
//! Fixtures come from `scripts/parity/dump_fixtures.py`, pydantic's schemas
//! included (`python_schemas.json`). `spec/schemas/` is written from the Rust
//! types (`fabtwin schema`) and checked here against pydantic's. Regenerate
//! the fixtures when the Python models change.

use std::collections::BTreeSet;
use std::path::PathBuf;

use fabtwin_core::*;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn read_json(path: PathBuf) -> Value {
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    serde_json::from_str(&text).unwrap()
}

/// pydantic's JSON Schema of one object (`model_json_schema()`).
fn python_schema(name: &str) -> Value {
    let all = read_json(root().join("crates/fabtwin-core/tests/fixtures/python_schemas.json"));
    all.get(name).unwrap_or_else(|| panic!("no Python schema for {name}")).clone()
}

/// JSON equality where 6 and 6.0 are the same number.
fn json_eq(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x.as_f64() == y.as_f64(),
        (Value::Array(x), Value::Array(y)) => x.len() == y.len() && x.iter().zip(y).all(|(p, q)| json_eq(p, q)),
        (Value::Object(x), Value::Object(y)) => {
            x.len() == y.len() && x.iter().all(|(k, v)| y.get(k).is_some_and(|w| json_eq(v, w)))
        }
        _ => a == b,
    }
}

/// Parses `raw` as `T`, writes it back and compares with what Python made of it.
fn assert_same<T: DeserializeOwned + Serialize + Validate>(what: &str, raw: &Value, python: &Value) {
    let obj: T = from_value(raw.clone()).unwrap_or_else(|e| panic!("{what}: {e}"));
    let rust = serde_json::to_value(&obj).unwrap();
    assert!(json_eq(&rust, python), "{what} differs\n rust:   {rust}\n python: {python}");
}

fn each<T: DeserializeOwned + Serialize + Validate>(section: &str, raw: &Value, python: &Value) {
    let (raw, python) = (raw[section].as_array().unwrap(), python[section].as_array().unwrap());
    assert_eq!(raw.len(), python.len(), "{section}: count");
    for (i, (r, p)) in raw.iter().zip(python).enumerate() {
        assert_same::<T>(&format!("{section}[{i}]"), r, p);
    }
}

#[test]
fn minifab_inputs_match_python() {
    let raw = read_json(root().join("examples/minifab/fabspec.json"));
    let python = read_json(root().join("crates/fabtwin-core/tests/fixtures/minifab_inputs.json"));
    each::<ProductSpec>("products", &raw, &python);
    assert_same::<SiteSpec>("site", &raw["site"], &python["site"]);
    each::<Route>("routes", &raw, &python);
    each::<EquipmentType>("equipment", &raw, &python);
    each::<Recipe>("recipes", &raw, &python);
    each::<ToolSetting>("tool_settings", &raw, &python);

    let defaults = serde_json::to_value(Scenario::new("s")).unwrap();
    assert!(json_eq(&defaults, &python["scenario_defaults"]), "Scenario defaults: {defaults}");
    assert_eq!(from_json::<Scenario>(r#"{"id": "s"}"#).unwrap(), Scenario::new("s"));
}

#[test]
fn events_round_trip_byte_for_byte() {
    let path = root().join("crates/fabtwin-core/tests/fixtures/events_sample.jsonl");
    let lines: Vec<String> = std::fs::read_to_string(&path).unwrap().lines().map(str::to_owned).collect();
    let events: Vec<SimEvent> = read_jsonl(&path).unwrap().collect::<Result<_, _>>().unwrap();
    assert_eq!(events.len(), lines.len());
    for (ev, line) in events.iter().zip(&lines) {
        assert_eq!(&serde_json::to_string(ev).unwrap(), line);
    }
    let kinds: BTreeSet<EventKind> = events.iter().map(|e| e.kind).collect();
    assert_eq!(kinds.len(), EventKind::ALL.len(), "fixture should cover every event kind");
}

/// Python's schema of one object or one of its `$defs`.
fn object_schemas(schema: &Value) -> Vec<(String, &Value)> {
    let mut out = vec![(String::from("<root>"), schema)];
    if let Some(defs) = schema.get("$defs").and_then(Value::as_object) {
        out.extend(defs.iter().filter(|(_, d)| d.get("properties").is_some()).map(|(k, d)| (k.clone(), d)));
    }
    out
}

fn keys(v: Option<&Value>) -> BTreeSet<String> {
    match v {
        Some(Value::Object(m)) => m.keys().cloned().collect(),
        Some(Value::Array(a)) => a.iter().filter_map(|x| x.as_str().map(str::to_owned)).collect(),
        _ => BTreeSet::new(),
    }
}

#[test]
fn schemas_match_python_models() {
    for (name, rust) in schema::all() {
        let python = python_schema(name);
        assert_eq!(rust["$id"], python["$id"], "{name}: $id");
        assert_eq!(rust["x-fabtwin-schema-version"], python["x-fabtwin-schema-version"], "{name}: version");

        for (def, py) in object_schemas(&python) {
            let rs = if def == "<root>" { &rust } else { &rust["$defs"][&def] };
            let at = format!("{name}/{def}");
            assert_eq!(keys(rs.get("properties")), keys(py.get("properties")), "{at}: properties");
            assert_eq!(keys(rs.get("required")), keys(py.get("required")), "{at}: required");
            for (field, prop) in py["properties"].as_object().unwrap() {
                let Some(want) = prop.get("default") else { continue };
                let got = rs["properties"][field].get("default");
                let ok = match got {
                    Some(g) => json_eq(g, want),
                    None => want.is_null(),
                };
                assert!(ok, "{at}.{field}: default {got:?}, python {want}");
            }
        }
    }
}

/// Enum values of a Python property, direct or inside `anyOf`.
fn python_enum(prop: &Value) -> Vec<String> {
    let direct = prop.get("enum").into_iter();
    let nested = prop.get("anyOf").and_then(Value::as_array).into_iter().flatten().filter_map(|v| v.get("enum"));
    direct.chain(nested).flat_map(|e| e.as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_owned())).collect()
}

fn rust_enum<E: Copy + std::fmt::Display>(all: &[E]) -> Vec<String> {
    all.iter().map(ToString::to_string).collect()
}

#[test]
fn enum_values_match_python_literals() {
    let py = python_schema;
    let (ev, eq, amhs, rd) = (py("SimEvent"), py("EquipmentType"), py("AmhsGraph"), py("SensorReading"));
    assert_eq!(python_enum(&ev["properties"]["kind"]), rust_enum(EventKind::ALL));
    assert_eq!(python_enum(&ev["properties"]["source"]), rust_enum(Source::ALL));
    assert_eq!(python_enum(&rd["properties"]["source"]), rust_enum(Source::ALL));
    assert_eq!(python_enum(&eq["properties"]["failure_dist"]), rust_enum(FailureDist::ALL));
    assert_eq!(python_enum(&eq["properties"]["repair_dist"]), rust_enum(RepairDist::ALL));
    assert_eq!(python_enum(&amhs["$defs"]["AmhsNode"]["properties"]["kind"]), rust_enum(NodeKind::ALL));
}

#[test]
fn spec_schemas_are_up_to_date() {
    let stale = schema::stale(&root().join("spec/schemas"));
    assert!(stale.is_empty(), "spec/schemas out of date, run `cargo run -p fabtwin-cli -- schema`: {stale:?}");
}
