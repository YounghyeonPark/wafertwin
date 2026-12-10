//! Parity with wafertwin.capacity (frozen fixtures, tag `python-reference-final`),
//! plus the capacity checks of tests/test_e2e.py.

use std::collections::BTreeMap;

use serde::de::DeserializeOwned;
use serde_json::Value;
use wafertwin_capacity::*;
use wafertwin_core::{EquipmentType, ProductSpec, Route, from_value};

fn read(path: &str) -> Value {
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

struct Fab {
    products: Vec<ProductSpec>,
    routes: BTreeMap<String, Route>,
    equipment: BTreeMap<String, EquipmentType>,
}

fn list<T: DeserializeOwned + wafertwin_core::Validate>(v: &Value) -> Vec<T> {
    v.as_array().unwrap().iter().map(|x| from_value(x.clone()).unwrap()).collect()
}

fn minifab() -> Fab {
    let spec = read(concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/minifab/fabspec.json"));
    Fab {
        products: list(&spec["products"]),
        routes: list::<Route>(&spec["routes"]).into_iter().map(|r| (r.id.clone(), r)).collect(),
        equipment: list::<EquipmentType>(&spec["equipment"]).into_iter().map(|e| (e.id.clone(), e)).collect(),
    }
}

#[test]
fn plans_match_python() {
    let fab = minifab();
    let want = read(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/python.json"));
    for case in want.as_array().unwrap() {
        let target = case["target"].as_f64().unwrap();
        let groups = plan(&fab.products, &fab.routes, &fab.equipment, target).unwrap();
        let got = serde_json::to_value(&groups).unwrap();
        assert_eq!(got, case["groups"], "target {target}");
    }
}

#[test]
fn planned_utilization_stays_under_target() {
    let fab = minifab();
    let groups = plan(&fab.products, &fab.routes, &fab.equipment, DEFAULT_TARGET_UTILIZATION).unwrap();
    assert!(!groups.is_empty());
    assert!(groups.iter().all(|g| g.utilization_planned.unwrap() <= 0.85 && g.count >= 1));
}

#[test]
fn rejects_bad_target_and_unknown_route() {
    let fab = minifab();
    for t in [0.0, -0.1, 1.01, f64::NAN] {
        assert!(matches!(plan(&fab.products, &fab.routes, &fab.equipment, t), Err(CapacityError::Target(_))));
    }
    let mut products = fab.products.clone();
    products[0].route_id = "nope".into();
    let err = plan(&products, &fab.routes, &fab.equipment, 0.85).unwrap_err();
    assert!(matches!(err, CapacityError::UnknownRoute { .. }), "{err}");
}
