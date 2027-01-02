//! `run` and `fit` warn when a group's tools do their PMs at the same time.

use std::path::Path;

use serde_json::{Value, json};
use wafertwin_cli::{
    FitRun, Format, LoadCurve, Options, curve_pm_overlaps, fit_events, line_pm_overlaps, parse_combo, read_event_file,
    report, run_example,
};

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

    // asked for alone, as before a search
    let line = |stagger: bool| {
        let opts = Options::default().with(|o| {
            o.horizon_h = 24.0 * 60.0;
            o.pm_stagger = stagger;
        });
        line_pm_overlaps(&spec, &opts, &[]).unwrap()
    };
    assert_eq!(line(false), together.pm_overlaps);
    assert!(line(true).is_empty());

    let (spread, fitted) = run(true, false);
    assert!(spread.pm_overlaps.is_empty() && fitted.pm_overlaps.is_empty(), "{:?}", spread.pm_overlaps);
    assert!(!report(&spread).join("\n").contains("warning"));
}

#[test]
fn searches_warn_before_they_start_on_a_line_whose_pms_come_together() {
    let dir = tempfile::tempdir().unwrap();
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/minifab/fabspec.json");
    let given: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let mut with_pm = given.clone();
    for eq in with_pm["equipment"].as_array_mut().unwrap() {
        eq["pm"] = json!([{"name": "clean", "every_h": 48.0, "duration_h": 4.0}]);
    }
    let write = |name: &str, spec: &Value| {
        let p = dir.path().join(name);
        std::fs::write(&p, spec.to_string()).unwrap();
        p
    };
    let (pm, none) = (write("pm.json", &with_pm), write("none.json", &given));
    let warned = |spec: &Path, args: &str| {
        let mut args = args.split_whitespace();
        let out = std::process::Command::new(env!("CARGO_BIN_EXE_wafertwin"))
            .arg(args.next().unwrap())
            .arg(spec)
            .args(args)
            .args(["--horizon-h", "480"])
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&out.stderr).into_owned();
        assert!(out.status.success(), "{text}");
        assert!(!String::from_utf8_lossy(&out.stdout).contains("warning"));
        text.contains("PMs on many tools at once") && text.contains("may not hold once --pm-stagger")
    };
    for search in [
        "tune-pm --types ETCH --factors 2",
        "tune-joint --control conwip --types ETCH --factors 2 --rounds 1",
        "tune --control conwip",
        "improve --types ETCH --levers pm:0.5",
        "downtime --types ETCH --causes pm --seeds 1",
        "break-even --types ETCH --seeds 2 --max-factor 2",
        "keep-up --seeds 1 --step 0.5",
        "load-curve --seeds 1 --factors 1",
    ] {
        assert!(warned(&pm, search), "{search}");
        assert!(!warned(&pm, &format!("{search} --pm-stagger")), "{search}");
    }
    assert!(!warned(&none, "improve --types ETCH --levers tool"));
    // stops of the whole line are meant to come together
    assert!(!warned(&pm, "keep-up --seeds 1 --step 0.5 --pm-window 48"));
}

#[test]
fn searches_warn_of_the_line_with_its_base_levers() {
    let dir = tempfile::tempdir().unwrap();
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/minifab/fabspec.json");
    let mut raw: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    // METRO has one tool: nothing to come together with until it gets a second
    for eq in raw["equipment"].as_array_mut().unwrap() {
        if eq["id"] == "METRO" {
            eq["pm"] = json!([{"name": "clean", "every_h": 48.0, "duration_h": 4.0}]);
        }
    }
    let spec = dir.path().join("spec.json");
    std::fs::write(&spec, raw.to_string()).unwrap();
    let opts = Options::default().with(|o| o.horizon_h = 480.0);
    let keys = |base: &str| -> Vec<String> {
        let base = if base.is_empty() { Vec::new() } else { parse_combo(base).unwrap() };
        line_pm_overlaps(&spec, &opts, &base).unwrap().into_iter().map(|o| o.key).collect()
    };
    assert!(keys("").is_empty());
    assert_eq!(keys("METRO=tool"), ["METRO"]);
    assert!(keys("LITHO=tool").is_empty());
    assert!(line_pm_overlaps(&spec, &opts, &parse_combo("NONE=tool").unwrap()).is_err());

    for search in [
        "improve --types ETCH --levers tool --seeds 1",
        "keep-up --seeds 1 --step 0.5",
        "load-curve --seeds 1 --factors 1",
    ] {
        let warned = |more: &[&str]| {
            let mut args = search.split_whitespace();
            let out = std::process::Command::new(env!("CARGO_BIN_EXE_wafertwin"))
                .arg(args.next().unwrap())
                .arg(&spec)
                .args(args)
                .args(["--horizon-h", "480"])
                .args(more)
                .output()
                .unwrap();
            let text = String::from_utf8_lossy(&out.stderr).into_owned();
            assert!(out.status.success(), "{text}");
            text.contains("PMs on many tools at once")
        };
        assert!(!warned(&[]), "{search}");
        assert!(warned(&["--base", "METRO=tool"]), "{search}");
        assert!(!warned(&["--base", "METRO=tool", "--pm-stagger"]), "{search}");
    }
}

#[test]
fn a_comparison_warns_of_pms_that_come_together_in_one_line_only() {
    let dir = tempfile::tempdir().unwrap();
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/minifab/fabspec.json");
    let mut raw: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let pm = json!([{"name": "clean", "every_h": 48.0, "duration_h": 4.0}]);
    let mut etch = Value::Null;
    for eq in raw["equipment"].as_array_mut().unwrap() {
        if eq["id"] == "METRO" || eq["id"] == "ETCH" {
            eq["pm"] = pm.clone();
        }
        if eq["id"] == "ETCH" {
            etch = eq.clone();
        }
    }
    let spec = dir.path().join("spec.json");
    std::fs::write(&spec, raw.to_string()).unwrap();
    etch["pm"] = json!([]);
    let case = dir.path().join("no-etch-pm.json");
    std::fs::write(&case, json!({"ETCH": etch}).to_string()).unwrap();

    let opts = Options::default().with(|o| o.horizon_h = 480.0);
    let curve = LoadCurve::default().with(|c| {
        c.lines = vec![
            ("metro".into(), parse_combo("METRO=tool").unwrap()),
            ("litho".into(), parse_combo("LITHO=tool").unwrap()),
        ];
        c.cases = vec![("no etch pm".into(), serde_json::from_value(json!({"ETCH": etch})).unwrap())];
    });
    let found = curve_pm_overlaps(&spec, &opts, &curve).unwrap();
    let keys = |k: usize| found[k].overlaps.iter().map(|o| o.key.as_str()).collect::<std::collections::BTreeSet<_>>();
    let seen: Vec<_> = found
        .iter()
        .map(|l| (l.name.as_str(), l.case.is_some(), l.only_here.join("+"), l.only_there.join("+")))
        .collect();
    let want = |name, case, here: &str, there: &str| (name, case, here.to_string(), there.to_string());
    assert_eq!(
        seen,
        [
            want("as given", false, "", ""),
            want("metro", false, "METRO", ""),
            want("litho", false, "", ""),
            want("as given", true, "", "ETCH"),
            want("metro", true, "METRO", ""),
            want("litho", true, "", ""),
        ]
    );
    assert_eq!(keys(0), ["ETCH"].into());
    assert_eq!(keys(1), ["ETCH", "METRO"].into());
    assert!(keys(3).is_empty());
    // the line alone says the same
    let alone = line_pm_overlaps(&spec, &opts, &parse_combo("METRO=tool").unwrap()).unwrap();
    assert_eq!(found[1].overlaps, alone);

    let stderr = |more: &[&str]| {
        let out = std::process::Command::new(env!("CARGO_BIN_EXE_wafertwin"))
            .arg("load-curve")
            .arg(&spec)
            .args(["--seeds", "2", "--factors", "1", "--horizon-h", "480", "--line", "metro=METRO=tool"])
            .args(["--line", "litho=LITHO=tool"])
            .arg("--case")
            .arg(format!("none={}", case.display()))
            .args(more)
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&out.stderr).into_owned();
        assert!(out.status.success(), "{text}");
        text
    };
    let text = stderr(&[]);
    for line in [
        "warning: metro: PMs on many tools at once here and not in the line as given: METRO;",
        "warning: as given (case none): PMs on many tools at once without the case and not here: ETCH;",
        "warning: metro (case none): PMs on many tools at once here and not in the line as given: METRO;",
    ] {
        assert!(text.contains(line), "{text}");
    }
    assert!(!text.contains("warning: litho"), "{text}");
    for more in [&["--pm-stagger"][..], &["--pm-window", "48"]] {
        assert!(!stderr(more).contains("warning"), "{more:?}");
    }
}

#[test]
fn a_run_with_stops_starts_its_pms_there() {
    let dir = tempfile::tempdir().unwrap();
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/minifab/fabspec.json");
    let mut raw: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    for (i, eq) in raw["equipment"].as_array_mut().unwrap().iter_mut().enumerate() {
        eq["pm"] = json!([{"name": "clean", "every_h": 40.0 + i as f64, "duration_h": 2.0}]);
    }
    let spec = dir.path().join("spec.json");
    std::fs::write(&spec, raw.to_string()).unwrap();
    let out = dir.path().join("out");
    let run = |args: &[&str]| {
        std::process::Command::new(env!("CARGO_BIN_EXE_wafertwin"))
            .arg("run")
            .arg(&spec)
            .arg("--out")
            .arg(&out)
            .args(["--horizon-h", "480", "--sensor-period-min", "1440"])
            .args(args)
            .output()
            .unwrap()
    };
    let done = run(&["--pm-window", "48"]);
    assert!(done.status.success() && !String::from_utf8_lossy(&done.stdout).contains("warning"));
    let events = read_event_file(&out).unwrap();
    let starts: Vec<f64> =
        events.iter().filter(|e| e.state.as_deref() == Some("PM")).map(|e| (e.t / 60.0) % 48.0).collect();
    // the longest job takes 4 h
    assert!(starts.len() > 60 && starts.iter().all(|&h| h < 4.5), "{starts:?}");
    assert!(starts.iter().filter(|&&h| h == 0.0).count() > 10);
    for bad in ["0", "-3", "x"] {
        assert!(!run(&["--pm-window", bad]).status.success());
    }
}
