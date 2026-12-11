//! Planned step times checked against timed recipes.

use std::collections::BTreeMap;

use serde_json::{Value, json};
use wafertwin_capacity::recipe_time_issues;
use wafertwin_core::{ProductSpec, Recipe, Route, from_value};

fn product(id: &str, lot_size: u32) -> ProductSpec {
    from_value(json!({"id": id, "name": id, "route_id": "R", "wafer_starts_per_month": 100.0, "lot_size": lot_size}))
        .unwrap()
}

fn issues(process_time_min: f64, batch: u32, recipe: Value, products: &[ProductSpec]) -> Vec<String> {
    let step = json!({"id": "S", "name": "S", "tool_group": "A", "process_time_min": process_time_min,
                      "batch_size_lots": batch, "recipe_id": "RC"});
    let route: Route = from_value(json!({"id": "R", "steps": [step]})).unwrap();
    let mut r = json!({"id": "RC", "equipment_type": "A", "phases": [{"name": "run", "duration": 1.0}]});
    r.as_object_mut().unwrap().extend(recipe.as_object().unwrap().clone());
    let recipe: Recipe = from_value(r).unwrap();
    recipe_time_issues(products, &BTreeMap::from([("R".into(), route)]), &BTreeMap::from([("RC".into(), recipe)]))
}

#[test]
fn a_step_within_the_tolerance_passes() {
    // 5 + 1 x 25 = 30 min for a lot of 25 wafers; 10 % either side passes
    let timed = json!({"time_min": 5.0, "wafer_time_min": 1.0});
    for t in [27.0, 30.0, 33.0] {
        assert!(issues(t, 1, timed.clone(), &[product("P", 25)]).is_empty(), "{t}");
    }
    assert!(issues(99.0, 1, json!({}), &[product("P", 25)]).is_empty(), "untimed recipes are not checked");
}

#[test]
fn a_step_off_its_recipe_time_is_reported_per_batch_size() {
    let timed = json!({"time_min": 5.0, "wafer_time_min": 1.0});
    let got = issues(40.0, 1, timed.clone(), &[product("P", 25)]);
    assert_eq!(got, ["step S: process_time_min 40 but recipe RC takes 30 min for 25 wafers (1 lots of P)"]);
    // batches of 2 lots: 5 + 50; a product with 10-wafer lots: 5 + 20
    let got = issues(55.0, 2, timed, &[product("P", 25), product("Q", 25), product("T", 10)]);
    assert_eq!(got, ["step S: process_time_min 55 but recipe RC takes 25 min for 20 wafers (2 lots of T)"]);
}
