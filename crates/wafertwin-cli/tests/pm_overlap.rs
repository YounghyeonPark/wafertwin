//! `run` and `fit` warn when a group's tools do their PMs at the same time.

use std::path::Path;

use serde_json::{Value, json};
use wafertwin_cli::{FitRun, Format, Options, fit_events, read_event_file, report, run_example};

#[test]
fn a_run_and_its_log_warn_of_pms_that_come_together() {
    let dir = tempfile::tempdir().unwrap();
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/minifab/fabspec.json");
    let mut raw: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    for eq in raw["equipment"].as_array_mut().unwrap() {
        eq["pm"] = json!([{"name": "clean", "every_h": 100.0, "duration_h": 8.0}]);
    }
    let spec = dir.path().join("spec.json");
    std::fs::write(&spec, raw.to_string()).unwrap();
    let run = |stagger: bool, stream: bool| {
        let out = dir.path().join(format!("{stagger}{stream}"));
        let opts = Options::default().with(|o| {
            o.horizon_h = 24.0 * 60.0;
            o.format = Format::Parquet;
            o.sensor_period_min = 1440.0;
            o.pm_stagger = stagger;
            o.stream = stream;
        });
        let s = run_example(&spec, &out, &opts).unwrap();
        let fitted =
            fit_events(&read_event_file(&out).unwrap(), None, &FitRun::default().with(|r| r.plan = false)).unwrap();
        (s, fitted)
    };
    let (together, fitted) = run(false, false);
    assert!(together.pm_overlaps.iter().any(|o| o.key == "ETCH" && o.most == o.tools), "{:?}", together.pm_overlaps);
    let lost: Vec<f64> = together.pm_overlaps.iter().map(|o| o.together * o.expected).collect();
    assert!(lost.is_sorted_by(|a, b| a >= b), "{lost:?}");
    let text = report(&together).join("\n");
    assert!(text.contains("warning: ") && text.contains("--pm-stagger spreads them"), "{text}");
    // the log says the same (in the mini fab a group is its tools' name)
    assert_eq!(fitted.pm_overlaps, together.pm_overlaps);
    // and so does a streamed run
    assert_eq!(run(false, true).0.pm_overlaps, together.pm_overlaps);

    let (spread, fitted) = run(true, false);
    assert!(spread.pm_overlaps.is_empty() && fitted.pm_overlaps.is_empty(), "{:?}", spread.pm_overlaps);
    assert!(!report(&spread).join("\n").contains("warning"));
}
