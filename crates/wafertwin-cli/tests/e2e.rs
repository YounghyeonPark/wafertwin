//! `wafertwin run` against `examples/minifab/run.py` (run.py must have run): given
//! run.py's layout, every output file is the same. Before stage 8c (ADR 0005)
//! run.py was the Python reference; now it runs the public Python API on the
//! engine, so this checks that API against the CLI.

use std::path::PathBuf;

use wafertwin_cli::{Options, report, run_example};
use wafertwin_core::Layout;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

const OUTPUTS: [&str; 9] = [
    "tool_groups.json",
    "layout.json",
    "events.jsonl",
    "sensors.csv",
    "sensors_trace.csv",
    "sensor_catalog.json",
    "kpis.json",
    "fab.usda",
    "scene.json",
];

#[test]
fn outputs_equal_python_given_its_layout() {
    let python = root().join("examples/minifab/out");
    let Ok(layout) = std::fs::read_to_string(python.join("layout.json")) else {
        eprintln!("skipped: run examples/minifab/run.py first");
        return;
    };
    let layout: Layout = wafertwin_core::from_json(&layout).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let opts = {
        let mut v = Options::default();
        v.layout = Some(layout);
        v
    };
    let summary = run_example(&root().join("examples/minifab/fabspec.json"), dir.path(), &opts).unwrap();
    for name in OUTPUTS {
        let ours = std::fs::read(dir.path().join(name)).unwrap();
        let theirs = std::fs::read(python.join(name)).unwrap();
        // Python's Path.write_text writes \r\n on Windows; the CSVs use \r\n everywhere
        let theirs = if name.ends_with(".csv") {
            theirs
        } else {
            String::from_utf8(theirs).unwrap().replace("\r\n", "\n").into_bytes()
        };
        if ours != theirs {
            let (a, b) = (String::from_utf8_lossy(&theirs), String::from_utf8_lossy(&ours));
            let line = a.lines().zip(b.lines()).position(|(x, y)| x != y);
            panic!(
                "{name} differs at line {:?}: python {:?} / rust {:?}",
                line.map(|l| l + 1),
                line.map(|l| a.lines().nth(l)),
                line.map(|l| b.lines().nth(l))
            );
        }
    }
    let lines = report(&summary);
    assert!(lines.iter().any(|l| l.starts_with("lots released 374, shipped 360")), "{lines:#?}");
}

#[test]
fn the_rust_layout_has_no_overlaps_and_the_run_is_consistent() {
    let dir = tempfile::tempdir().unwrap();
    let opts = {
        let mut v = Options::default();
        v.horizon_h = 48.0;
        v
    };
    let summary = run_example(&root().join("examples/minifab/fabspec.json"), dir.path(), &opts).unwrap();
    for name in OUTPUTS {
        assert!(dir.path().join(name).metadata().unwrap().len() > 0, "{name}");
    }
    assert!(summary.layout_issues.is_empty() && summary.spec_issues.is_empty());
    let k = &summary.kpis;
    assert_eq!(k.lots_released as i64, k.lots_shipped as i64 + k.wip_end);
    let layout: Layout =
        wafertwin_core::from_json(&std::fs::read_to_string(dir.path().join("layout.json")).unwrap()).unwrap();
    // FURNACE tools are 5 m deep in a 6 m bay: one row now
    let furnace: Vec<_> = layout.placements.iter().filter(|p| p.tool_group == "FURNACE").collect();
    assert!(furnace.len() == 2 && furnace.iter().all(|p| p.rotation_deg == 90.0) && furnace[0].y_m != furnace[1].y_m);
}
