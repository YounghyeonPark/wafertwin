//! wafertwin-ingest against the Python reference: the minifab spec loads into the
//! same objects as `wafertwin.ingest.load` (fixture of wafertwin-core).

use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use wafertwin_core::Registry;
use wafertwin_ingest::{FabInputs, FabSpecJson, IngestError, load, register};

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn registry() -> Registry {
    let mut r = Registry::new();
    register(&mut r);
    r
}

fn minifab() -> FabInputs {
    load(&root().join("examples/minifab/fabspec.json"), None, &registry()).unwrap()
}

#[test]
fn minifab_loads_like_python() {
    let fab = minifab();
    let text =
        std::fs::read_to_string(root().join("crates/wafertwin-core/tests/fixtures/minifab_inputs.json")).unwrap();
    let want: Value = serde_json::from_str(&text).unwrap();
    let v = |x: &dyn erased::Ser| x.value();
    assert_eq!(v(&fab.products), want["products"]);
    assert_eq!(v(&fab.site), want["site"]);
    assert_eq!(v(&fab.routes_in_order().collect::<Vec<_>>()), want["routes"]);
    // Python keeps the spec's order; ours is by id, so compare as sets
    let sorted = |x: &Value| {
        let mut items = x.as_array().unwrap().clone();
        items.sort_by_key(|i| i["id"].as_str().unwrap().to_string());
        Value::Array(items)
    };
    assert_eq!(v(&fab.equipment.values().collect::<Vec<_>>()), sorted(&want["equipment"]));
    assert_eq!(v(&fab.recipes.values().collect::<Vec<_>>()), sorted(&want["recipes"]));
    assert_eq!(v(&fab.tool_settings), want["tool_settings"]);
    let steps = fab.steps();
    assert!(steps.values().all(|s| fab.routes.values().any(|r| r.steps.contains(s))));
    assert!(!steps.is_empty());
}

/// `serde_json::to_value` for heterogeneous references.
mod erased {
    pub trait Ser {
        fn value(&self) -> serde_json::Value;
    }
    impl<T: serde::Serialize> Ser for T {
        fn value(&self) -> serde_json::Value {
            serde_json::to_value(self).unwrap()
        }
    }
}

fn write(dir: &Path, name: &str, v: &Value) -> PathBuf {
    let p = dir.join(name);
    std::fs::write(&p, v.to_string()).unwrap();
    p
}

#[test]
fn bad_specs_are_rejected() {
    let spec: Value =
        serde_json::from_str(&std::fs::read_to_string(root().join("examples/minifab/fabspec.json")).unwrap()).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let reg = registry();

    let mut missing = spec.clone();
    missing.as_object_mut().unwrap().remove("routes");
    let err = load(&write(dir.path(), "a.json", &missing), None, &reg).unwrap_err();
    assert!(matches!(err, IngestError::Section("routes", _)), "{err}");

    let mut unknown_field = spec.clone();
    unknown_field["equipment"][0]["colour"] = json!("red");
    let err = load(&write(dir.path(), "b.json", &unknown_field), None, &reg).unwrap_err();
    assert!(matches!(err, IngestError::Invalid { section: "equipment", index: 0, .. }), "{err}");

    let mut bad_value = spec.clone();
    bad_value["routes"][0]["steps"][0]["process_time_min"] = json!(-1);
    let err = load(&write(dir.path(), "c.json", &bad_value), None, &reg).unwrap_err();
    assert!(err.to_string().contains("process_time_min"), "{err}");

    let mut optional = spec;
    optional.as_object_mut().unwrap().remove("recipes");
    optional.as_object_mut().unwrap().remove("tool_settings");
    let fab = load(&write(dir.path(), "d.json", &optional), None, &reg).unwrap();
    assert!(fab.recipes.is_empty() && fab.tool_settings.is_empty());

    let yaml = dir.path().join("spec.yaml");
    std::fs::write(&yaml, "x").unwrap();
    assert!(matches!(load(&yaml, None, &reg), Err(IngestError::NoReader(_))));
    assert!(matches!(load(&yaml, Some("nope"), &reg), Err(IngestError::Plugin(_))));
    assert!(reg.ingest.contains(FabSpecJson::NAME));
}

#[test]
fn a_repeated_route_id_replaces_in_place() {
    let raw = json!({
        "products": [], "site": {"id": "s", "cleanroom_width_m": 10, "cleanroom_length_m": 10},
        "routes": [{"id": "B", "steps": []}, {"id": "A", "steps": []},
                   {"id": "B", "steps": [{"id": "S", "name": "s", "tool_group": "T", "process_time_min": 1}]}],
        "equipment": []
    });
    let fab = FabInputs::from_raw(&raw).unwrap();
    assert_eq!(fab.route_order, ["B", "A"]);
    assert_eq!(fab.routes["B"].steps.len(), 1);
}
