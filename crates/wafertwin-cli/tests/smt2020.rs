//! The whole pipeline on an SMT2020 workbook (the synthetic one of
//! wafertwin-ingest): fixed tool groups replace the capacity plan.

use std::path::PathBuf;

use wafertwin_cli::{Format, Options, run_example};

#[test]
fn an_smt2020_workbook_runs_end_to_end() {
    let book = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../wafertwin-ingest/tests/fixtures/smt2020_mini.xlsx");
    let out = tempfile::tempdir().unwrap();
    let opts = {
        let mut v = Options::default();
        v.horizon_h = 72.0;
        v
    };
    let s = run_example(&book, out.path(), &opts).unwrap();
    assert_eq!((s.groups, s.tools), (4, 57), "the workbook's counts, not a capacity plan");
    assert!(s.layout_issues.is_empty(), "{:?}", s.layout_issues);
    assert!(s.kpis.lots_shipped > 0 && s.kpis.lots_released > s.kpis.lots_shipped);
    assert_eq!(s.readings, 0, "SMT2020 has no sensors");
    for f in ["events.jsonl", "kpis.json", "layout.json", "fab.usda", "scene.json"] {
        assert!(out.path().join(f).is_file(), "{f}");
    }
}

#[test]
fn parquet_output_and_a_short_scene() {
    let book = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../wafertwin-ingest/tests/fixtures/smt2020_mini.xlsx");
    let out = tempfile::tempdir().unwrap();
    let opts = {
        let mut v = Options::default();
        v.horizon_h = 72.0;
        v.format = Format::Parquet;
        v.scene_hours = Some(12.0);
        v
    };
    let s = run_example(&book, out.path(), &opts).unwrap();
    for f in ["events.parquet", "sensors.parquet", "sensors_trace.parquet"] {
        assert!(out.path().join(f).is_file(), "{f}");
    }
    assert!(!out.path().join("events.jsonl").exists() && !out.path().join("sensors.csv").exists());
    let events = wafertwin_parquet::read_events(&out.path().join("events.parquet")).unwrap();
    let shipped = events.iter().filter(|e| e.kind == wafertwin_core::EventKind::LotShip).count();
    assert_eq!(shipped, s.kpis.lots_shipped);

    let scene: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(out.path().join("scene.json")).unwrap()).unwrap();
    let last = scene["states"].as_array().unwrap().iter().map(|s| s[0].as_f64().unwrap()).fold(0.0, f64::max);
    assert!(last <= 12.0 * 60.0 && last > 0.0, "{last}");
}
