//! `downtime_costs`: each cause of downtime taken away, paired by seed.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use wafertwin_cli::{Cause, DowntimeCost, DowntimeOptions, Options, downtime_costs};

/// The mini fab with PMs: ETCH 2 h every 8 h (a quarter of its time), CMP 1 h a day.
fn spec(dir: &Path) -> PathBuf {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/minifab/fabspec.json");
    let mut spec: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    for eq in spec["equipment"].as_array_mut().unwrap() {
        match eq["id"].as_str().unwrap() {
            "ETCH" => eq["pm"] = json!([{"name": "clean", "every_h": 8.0, "duration_h": 2.0}]),
            "CMP" => eq["pm"] = json!([{"name": "pad", "every_h": 24.0, "duration_h": 1.0}]),
            _ => {}
        }
    }
    let out = dir.join("fabspec.json");
    std::fs::write(&out, spec.to_string()).unwrap();
    out
}

/// The mini fab with LITHO steps alternating between setup states A and B
/// (30 min a change) and no other cause on LITHO.
fn setup_spec(dir: &Path) -> PathBuf {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/minifab/fabspec.json");
    let mut spec: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    for route in spec["routes"].as_array_mut().unwrap() {
        let mut n = 0;
        for step in route["steps"].as_array_mut().unwrap() {
            if step["tool_group"] == "LITHO" {
                step["setup"] = json!(if n % 2 == 0 { "A" } else { "B" });
                step["setup_min"] = json!(30.0);
                n += 1;
            }
        }
    }
    let out = dir.join("setups.json");
    std::fs::write(&out, spec.to_string()).unwrap();
    out
}

fn opts() -> Options {
    let mut v = Options::default();
    v.horizon_h = 24.0 * 14.0;
    v
}

#[test]
fn each_cause_is_priced_on_the_same_seeds() {
    let dir = tempfile::tempdir().unwrap();
    let mut seen: Vec<DowntimeCost> = Vec::new();
    let d =
        downtime_costs(&spec(dir.path()), &opts(), &DowntimeOptions::default(), &mut |c| seen.push(c.clone())).unwrap();
    assert_eq!(seen.len(), d.costs.len());
    assert_eq!(d.baseline.iter().map(|r| r.seed).collect::<Vec<_>>(), [0, 1, 2]);
    for c in &d.costs {
        assert_eq!(c.runs.iter().map(|r| r.seed).collect::<Vec<_>>(), [0, 1, 2]);
    }
    let pm: Vec<&DowntimeCost> = d.costs.iter().filter(|c| c.cause == Cause::Pm).collect();
    // all types first, then the types with PMs, most cycle time first
    assert_eq!(pm[0].type_id, None);
    assert_eq!(pm[0].tools, 5);
    let types: Vec<&str> = pm[1..].iter().map(|c| c.type_id.as_deref().unwrap()).collect();
    assert_eq!(types, ["ETCH", "CMP"]);
    // ETCH's PMs eat a quarter of its time: clearly costly
    let etch = pm[1];
    assert!(etch.cycle_time_h.unwrap() - etch.cycle_time_ci95.unwrap() > 0.0, "{etch:?}");
    assert!(pm[0].cycle_time_h.unwrap() >= etch.cycle_time_h.unwrap() - etch.cycle_time_ci95.unwrap());
    // the costs, recomputed from the runs
    let mean = |r: &[wafertwin_cli::Run]| r.iter().map(|r| r.cycle_time_h.unwrap()).sum::<f64>() / r.len() as f64;
    assert!((etch.cycle_time_h.unwrap() - (mean(&d.baseline) - mean(&etch.runs))).abs() < 1e-9);
    // failures: every failing type, after the PMs
    let failures = d.costs.iter().filter(|c| c.cause == Cause::Failures).count();
    assert!(failures > 2);
    assert!(d.costs.iter().position(|c| c.cause == Cause::Failures).unwrap() > 2);
}

#[test]
fn causes_and_types_are_chosen() {
    let dir = tempfile::tempdir().unwrap();
    let options = DowntimeOptions::default().with(|o| {
        o.types = vec!["ETCH".into(), "LITHO".into()];
        o.causes = vec![Cause::Pm];
        o.seeds = 2;
    });
    let d = downtime_costs(&spec(dir.path()), &opts(), &options, &mut |_| {}).unwrap();
    // LITHO has no PMs: ETCH alone, so no all-types row
    assert_eq!(d.costs.len(), 1);
    assert_eq!((d.costs[0].type_id.as_deref(), d.costs[0].cause), (Some("ETCH"), Cause::Pm));
    assert_eq!(d.baseline.len(), 2);
    let bad = DowntimeOptions::default().with(|o| o.types = vec!["NOPE".into()]);
    assert!(downtime_costs(&spec(dir.path()), &opts(), &bad, &mut |_| {}).unwrap_err().to_string().contains("NOPE"));
    assert_eq!("failures".parse::<Cause>(), Ok(Cause::Failures));
    assert!("pms".parse::<Cause>().is_err());
}

#[test]
fn setup_times_are_priced_by_taking_them_away() {
    let dir = tempfile::tempdir().unwrap();
    let only = DowntimeOptions::default().with(|o| {
        o.causes = vec![Cause::Setups];
        o.seeds = 2;
    });
    let d = downtime_costs(&setup_spec(dir.path()), &opts(), &only, &mut |_| {}).unwrap();
    // one type with setups: no "all types" row
    assert_eq!(d.costs.len(), 1, "{:?}", d.costs);
    let c = &d.costs[0];
    assert_eq!((c.cause, c.type_id.as_deref(), c.tools), (Cause::Setups, Some("LITHO"), 2));
    // half an hour at every LITHO visit: clearly costly
    assert!(c.cycle_time_h.unwrap() > 0.0, "{c:?}");
    // without setups nothing is priced
    let none = downtime_costs(&spec(dir.path()), &opts(), &only, &mut |_| {}).unwrap();
    assert!(none.costs.is_empty());
    assert_eq!("setups".parse::<Cause>().unwrap().name(), "setups");
}
