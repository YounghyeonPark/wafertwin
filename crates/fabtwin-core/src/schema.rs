//! JSON Schemas of the canonical objects, generated from the Rust types.
//!
//! These are the published schemas: `fabtwin schema` writes them into
//! `spec/schemas/` (ADR 0005). During migration the parity tests check that
//! they agree with the Python reference's pydantic schemas on fields, required
//! fields, defaults and enum values.

use schemars::{JsonSchema, schema_for};
use serde_json::{Value, json};

use crate::models::*;

fn render<T: JsonSchema>(name: &str) -> Value {
    let mut schema = serde_json::to_value(schema_for!(T)).expect("schema is JSON");
    let obj = schema.as_object_mut().expect("schema is an object");
    obj.insert("$id".into(), json!(format!("https://fabtwin.dev/schemas/{SCHEMA_VERSION}/{name}.json")));
    obj.insert("x-fabtwin-schema-version".into(), json!(SCHEMA_VERSION));
    schema
}

/// `(name, schema)` for each published object, in the order of `spec/schemas/`.
pub fn all() -> Vec<(&'static str, Value)> {
    macro_rules! schemas {
        ($($t:ident),+) => { vec![$((stringify!($t), render::<$t>(stringify!($t)))),+] };
    }
    schemas!(
        ProductSpec,
        SiteSpec,
        Route,
        EquipmentType,
        ToolGroup,
        Layout,
        AmhsGraph,
        Scenario,
        SimEvent,
        SensorSpec,
        SensorReading,
        Recipe,
        ToolSetting
    )
}

/// `(file name, text)` for each schema, as `spec/schemas/` holds them:
/// pretty JSON with two-space indents and a final newline.
pub fn files() -> Vec<(String, String)> {
    all()
        .into_iter()
        .map(|(name, v)| (format!("{name}.json"), serde_json::to_string_pretty(&v).expect("schema is JSON") + "\n"))
        .collect()
}

/// Writes [`files`] into `dir`, creating it.
pub fn write(dir: &std::path::Path) -> std::io::Result<usize> {
    std::fs::create_dir_all(dir)?;
    let files = files();
    for (name, text) in &files {
        std::fs::write(dir.join(name), text)?;
    }
    Ok(files.len())
}

/// The files in `dir` that are missing or differ from [`files`] (line ends aside).
pub fn stale(dir: &std::path::Path) -> Vec<String> {
    files()
        .into_iter()
        .filter(|(name, text)| {
            std::fs::read_to_string(dir.join(name)).map_or(true, |have| have.replace("\r\n", "\n") != *text)
        })
        .map(|(name, _)| name)
        .collect()
}
