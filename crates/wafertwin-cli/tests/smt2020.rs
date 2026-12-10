//! The whole pipeline on an SMT2020 workbook (the synthetic one of
//! wafertwin-ingest): fixed tool groups replace the capacity plan.

use std::path::PathBuf;

use wafertwin_cli::{Options, run_example};

#[test]
fn an_smt2020_workbook_runs_end_to_end() {
    let book = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../wafertwin-ingest/tests/fixtures/smt2020_mini.xlsx");
    let out = tempfile::tempdir().unwrap();
    let opts = Options { horizon_h: 72.0, ..Options::default() };
    let s = run_example(&book, out.path(), &opts).unwrap();
    assert_eq!((s.groups, s.tools), (4, 57), "the workbook's counts, not a capacity plan");
    assert!(s.layout_issues.is_empty(), "{:?}", s.layout_issues);
    assert!(s.kpis.lots_shipped > 0 && s.kpis.lots_released > s.kpis.lots_shipped);
    assert_eq!(s.readings, 0, "SMT2020 has no sensors");
    for f in ["events.jsonl", "kpis.json", "layout.json", "fab.usda", "scene.json"] {
        assert!(out.path().join(f).is_file(), "{f}");
    }
}
