//! An SMT2020 workbook on the floor and rails of a SMAT2022 workbook (the
//! synthetic ones of wafertwin-ingest).

use std::path::PathBuf;

use wafertwin_cli::{Options, run_example};

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../wafertwin-ingest/tests/fixtures").join(name)
}

#[test]
fn an_smt2020_fab_runs_on_smat2022_rails() {
    for vehicles in [None, Some(2)] {
        let out = tempfile::tempdir().unwrap();
        let opts = {
            let mut v = Options::default();
            v.horizon_h = 72.0;
            v.smat = Some(fixture("smat2022_mini.xlsx"));
            v.vehicles = vehicles;
            v
        };
        let s = run_example(&fixture("smt2020_mini.xlsx"), out.path(), &opts).unwrap();
        assert_eq!((s.groups, s.tools), (4, 57));
        let issues = s.layout_issues.join("\n");
        assert!(!issues.contains("placed\n") && !issues.ends_with("placed"), "{issues}");
        assert!(issues.contains("tool group Delay_1 (50 places) is not in the layout: placed in bay"), "{issues}");
        assert!(s.kpis.lots_shipped > 0, "{:?}", s.kpis);
        let layout: wafertwin_core::Layout =
            serde_json::from_str(&std::fs::read_to_string(out.path().join("layout.json")).unwrap()).unwrap();
        assert!(layout.placements.iter().any(|p| p.tool_id == "ETC03"), "the workbook's tool names");
        if vehicles.is_some() {
            let t = s.kpis.transport.as_ref().unwrap();
            assert_eq!(t.vehicles, 2);
            assert!(t.mean_move_min.is_some_and(|m| m > 0.0));
        }
    }
    // its own layout and rails: not with --stocker or --intrabay
    let out = tempfile::tempdir().unwrap();
    let opts = {
        let mut v = Options::default();
        v.smat = Some(fixture("smat2022_mini.xlsx"));
        v.intrabay = true;
        v
    };
    assert!(run_example(&fixture("smt2020_mini.xlsx"), out.path(), &opts).is_err());
}
