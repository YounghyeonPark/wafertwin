//! Synthetic fabs (wafertwin-ingest `synthetic`) through the whole pipeline.

use wafertwin_cli::{Format, Options, run_example};
use wafertwin_ingest::synthetic::{Params, generate};

fn small() -> Params {
    {
        let mut v = Params::default();
        v.tool_types = 12;
        v.layers = 6;
        v.products = 2;
        v.wafer_starts_per_month = 8000.0;
        v
    }
}

#[test]
fn the_same_seed_gives_the_same_fab() {
    assert_eq!(generate(&small()).unwrap(), generate(&small()).unwrap());
    let other = generate(&{
        let mut v = small();
        v.seed = 1;
        v
    })
    .unwrap();
    assert_ne!(other["routes"], generate(&small()).unwrap()["routes"], "process times are drawn from the seed");
    assert_eq!(other["equipment"], generate(&small()).unwrap()["equipment"]);
}

#[test]
fn every_tool_group_has_work_and_the_spec_reads() {
    let spec = generate(&small()).unwrap();
    let inputs = wafertwin_ingest::FabInputs::from_raw(&spec).unwrap();
    assert_eq!(inputs.equipment.len(), 12);
    assert_eq!(inputs.routes.len(), 2);
    let used: std::collections::BTreeSet<_> = inputs.steps().into_values().map(|s| s.tool_group).collect();
    assert_eq!(used.len(), 12, "{used:?}");
    assert!(
        generate(&{
            let mut v = small();
            v.tool_types = 8;
            v
        })
        .is_err(),
        "nine families need nine groups"
    );
    // more groups than steps: capped at the steps of each family
    let many = generate(&{
        let mut v = small();
        v.tool_types = 1000;
        v.layers = 3;
        v.products = 1;
        v
    })
    .unwrap();
    assert_eq!(many["equipment"].as_array().unwrap().len(), many["routes"][0]["steps"].as_array().unwrap().len());
}

#[test]
fn a_synthetic_fab_runs_end_to_end_and_fits_its_cleanroom() {
    let dir = tempfile::tempdir().unwrap();
    let spec = dir.path().join("fabspec.json");
    std::fs::write(&spec, serde_json::to_string(&generate(&small()).unwrap()).unwrap()).unwrap();
    let opts = {
        let mut v = Options::default();
        v.horizon_h = 24.0 * 7.0;
        v.sensor_period_min = 60.0;
        v.format = Format::Parquet;
        v.scene_hours = Some(1.0);
        v.vehicles = Some(20);
        v.stocker = true;
        v.intrabay = true;
        v.rail_blocking_m = Some(2.0);
        v
    };
    let s = run_example(&spec, &dir.path().join("out"), &opts).unwrap();
    assert_eq!(s.groups, 12);
    assert!(s.layout_issues.is_empty(), "{:?}", s.layout_issues);
    assert!(s.spec_issues.is_empty(), "{:?}", s.spec_issues);
    assert!(s.kpis.lots_shipped > 0, "{:?}", s.kpis.lots_released);
    let t = s.kpis.transport.as_ref().unwrap();
    assert!(t.moves > 0 && t.mean_blocked_min.is_some());
}

#[test]
fn a_fab_in_rows_lays_out_by_flow_and_runs() {
    let dir = tempfile::tempdir().unwrap();
    let spec = dir.path().join("fabspec.json");
    let p = {
        let mut v = small();
        v.tool_types = 16;
        v.rows = 2;
        v
    };
    std::fs::write(&spec, serde_json::to_string(&generate(&p).unwrap()).unwrap()).unwrap();
    let opts = {
        let mut v = Options::default();
        v.horizon_h = 24.0 * 5.0;
        v.sensor_period_min = 60.0;
        v.format = Format::Parquet;
        v.scene_hours = Some(1.0);
        v.vehicles = Some(12);
        v.stocker = true;
        v.intrabay = true;
        v.rail_blocking_m = Some(2.0);
        v.ports_on_line = true;
        v.solver = "bay-rows".into();
        v
    };
    let s = run_example(&spec, &dir.path().join("out"), &opts).unwrap();
    assert!(s.layout_issues.is_empty(), "{:?}", s.layout_issues);
    let layout: wafertwin_core::Layout =
        serde_json::from_str(&std::fs::read_to_string(dir.path().join("out/layout.json")).unwrap()).unwrap();
    let mut ys: Vec<f64> = layout.bays.iter().map(|b| b.y_m).collect();
    ys.sort_by(f64::total_cmp);
    ys.dedup();
    assert_eq!(ys.len(), 2, "two rows of bays");
    assert!(s.kpis.lots_shipped > 0);
    // a single row of the same groups needs a wider cleanroom
    let one = generate(&{
        let mut v = small();
        v.tool_types = 16;
        v
    })
    .unwrap();
    assert!(one["site"]["cleanroom_width_m"].as_f64() > generate(&p).unwrap()["site"]["cleanroom_width_m"].as_f64());
}
