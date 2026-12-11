//! Rework loops load their tool groups once per expected run.

use std::collections::BTreeMap;

use serde_json::json;
use wafertwin_capacity::{MINUTES_PER_MONTH, plan};
use wafertwin_core::{ProductSpec, Route, from_value};

#[test]
fn rework_adds_the_loops_expected_runs() {
    // 1 lot per month of a 10-day step at A: 1/3 of a tool, x 1.25 with 20 % rework
    let product: ProductSpec =
        from_value(json!({"id": "P", "name": "P", "route_id": "R", "wafer_starts_per_month": 25.0})).unwrap();
    let minutes = f64::from(MINUTES_PER_MONTH) / 3.0;
    let route = |p: f64| -> BTreeMap<String, Route> {
        let mut m = json!({"id": "M", "name": "M", "tool_group": "M", "process_time_min": 1.0});
        if p > 0.0 {
            m["rework_probability"] = json!(p);
            m["rework_to"] = json!("A");
        }
        let r = json!({"id": "R", "steps": [
            {"id": "A", "name": "A", "tool_group": "A", "process_time_min": minutes}, m]});
        [("R".to_string(), from_value(r).unwrap())].into()
    };
    let util =
        |p: f64| plan(std::slice::from_ref(&product), &route(p), &BTreeMap::new(), 1.0).unwrap()[0].utilization_planned;
    assert_eq!(util(0.0), Some(0.333));
    assert_eq!(util(0.2), Some(0.417));
}
