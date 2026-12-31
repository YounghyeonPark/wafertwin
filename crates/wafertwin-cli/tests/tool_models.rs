//! Tools with a model of their own, from a log to the levers.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use wafertwin_analytics::{Bound, PmAdvice};
use wafertwin_cli::{
    FitRun, Format, ImproveOptions, Lever, Options, equipment_from_json, fit_events, fitted_equipment, improve_line,
    planned_equipment, read_event_file, run_example, scale_pm,
};

const DAYS: f64 = 360.0;

/// The mini fab where only etchers fail, wearing out (shape 3), ETCH-02 in a
/// quarter of the others' time, with a PM that takes half their age.
fn spec(dir: &Path) -> PathBuf {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/minifab/fabspec.json");
    let mut raw: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    for eq in raw["equipment"].as_array_mut().unwrap() {
        if eq["id"] != "ETCH" {
            eq.as_object_mut().unwrap().remove("mtbf_h");
            continue;
        }
        eq["failure_dist"] = json!("weibull");
        eq["weibull_shape"] = json!(3.0);
        eq["mtbf_h"] = json!(200.0);
        eq["mttr_h"] = json!(10.0);
        eq["pm"] = json!([{"name": "clean", "every_h": 150.0, "duration_h": 1.0, "restoration": 0.5}]);
        eq["tools"] = json!({"ETCH-02": {"mtbf_h": 50.0}});
    }
    let out = dir.join("spec.json");
    std::fs::write(&out, raw.to_string()).unwrap();
    out
}

fn opts() -> Options {
    Options::default().with(|o| {
        o.horizon_h = 24.0 * DAYS;
        o.format = Format::Parquet;
        o.sensor_period_min = 1440.0;
    })
}

#[test]
fn a_bad_tool_goes_from_the_log_into_the_equipment_and_its_mending_has_a_price() {
    let dir = tempfile::tempdir().unwrap();
    let path = spec(dir.path());
    run_example(&path, dir.path(), &opts()).unwrap();
    let events = read_event_file(dir.path()).unwrap();
    let run = FitRun::default().with(|r| r.set_apart = true);
    let fitted = fit_events(&events, None, &run).unwrap();
    let eq = fitted_equipment(&path, &fitted, run.alpha, Bound::Fitted).unwrap();
    let etch = &eq["ETCH"];
    assert_eq!(etch.tools.keys().collect::<Vec<_>>(), ["ETCH-02"]);
    let near = |x: Option<f64>, want: f64| assert!((x.unwrap() / want - 1.0).abs() < 0.2, "{x:?} not {want}");
    near(etch.mtbf_h, 200.0);
    near(etch.of_tool("ETCH-02").mtbf_h, 50.0);

    // the bad tool is planned a PM more often than the others
    let planned = planned_equipment(&eq, &fitted);
    let every = |tool: &str| planned["ETCH"].of_tool(tool).pm[0].every_h.unwrap();
    let of = |key: &str| fitted.keys.iter().find(|k| k.fit.key == key).unwrap().plan.clone().unwrap();
    assert_eq!((of("ETCH").advice, of("ETCH/ETCH-02").advice), (PmAdvice::Pm, PmAdvice::Pm));
    assert!((every("ETCH-01") - of("ETCH").every_h.unwrap()).abs() < 1e-9);
    assert!((every("ETCH-02") - of("ETCH/ETCH-02").every_h.unwrap()).abs() < 1e-9);
    assert!(every("ETCH-02") < 0.6 * every("ETCH-01"));

    // the file is what --equipment reads, and mending the tool is worth hours
    let text = serde_json::to_string(&eq).unwrap();
    let with = opts().with(|o| {
        o.horizon_h = 24.0 * 90.0;
        o.equipment = equipment_from_json(&text).unwrap();
    });
    let o = ImproveOptions::default().with(|o| {
        o.levers = vec![Lever::Alike];
        o.seeds = 4;
    });
    let gains = improve_line(&path, &with, &o, &mut |_| {}).unwrap().gains;
    assert_eq!(gains.len(), 1);
    assert!(gains[0].type_id == "ETCH" && gains[0].cycle_time_h.unwrap() > 0.0, "{gains:?}");
}

#[test]
fn a_tool_with_its_own_pms_follows_its_types() {
    let eq = equipment_from_json(
        r#"{"E": {"id": "E", "name": "E", "footprint_m": [1.0, 1.0], "mtbf_h": 100.0, "mttr_h": 1.0,
            "pm": [{"name": "m", "every_h": 100.0, "duration_h": 4.0}],
            "tools": {"E-01": {"pm": [{"name": "m", "every_h": 30.0, "duration_h": 4.0}]}, "E-02": {"mtbf_h": 10.0}}}}"#,
    )
    .unwrap()
    .remove("E")
    .unwrap();
    let twice = scale_pm(&eq, 2.0).unwrap();
    assert_eq!((twice.pm[0].every_h, twice.of_tool("E-01").pm[0].every_h), (Some(200.0), Some(60.0)));
    assert_eq!(twice.of_tool("E-02").pm[0].every_h, Some(200.0));
    // the type's plan would fit, the tool's not
    assert!(scale_pm(&eq, 0.1).is_none());
    let none = scale_pm(&eq, 0.0).unwrap();
    assert_eq!(none.tools.keys().collect::<Vec<_>>(), ["E-02"]);
    assert!("alike:2".parse::<Lever>().is_err() && "alike".parse::<Lever>() == Ok(Lever::Alike));
}
