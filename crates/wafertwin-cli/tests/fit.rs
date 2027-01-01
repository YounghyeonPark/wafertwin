//! `fit_events` (`wafertwin fit`): failure models and PM plans from a run's
//! event file, JSONL and Parquet alike.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use wafertwin_analytics::{Bound, FailureLog, PmAdvice};
use wafertwin_cli::{
    FitRun, Format, GroupPms, Options, fit_events, fit_logs, fitted_equipment, read_event_file, read_failure_log,
    run_example,
};

/// The mini fab with ETCH failing by wear-out (Weibull 3) and a 1 h PM every
/// 48 h that restores half its age.
fn spec(dir: &Path) -> PathBuf {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/minifab/fabspec.json");
    let mut spec: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    for eq in spec["equipment"].as_array_mut().unwrap() {
        if eq["id"] == "ETCH" {
            eq["mtbf_h"] = json!(40.0);
            eq["failure_dist"] = json!("weibull");
            eq["weibull_shape"] = json!(3.0);
            eq["pm"] = json!([{"name": "clean", "every_h": 48.0, "duration_h": 1.0, "restoration": 0.5}]);
        }
    }
    let out = dir.join("fabspec.json");
    std::fs::write(&out, spec.to_string()).unwrap();
    out
}

#[test]
fn a_runs_events_give_the_same_fits_from_jsonl_and_parquet() {
    let dir = tempfile::tempdir().unwrap();
    let spec = spec(dir.path());
    let mut fitted = Vec::new();
    for (name, format) in [("text", Format::Text), ("parquet", Format::Parquet)] {
        let out = dir.path().join(name);
        let opts = {
            let mut v = Options::default();
            v.horizon_h = 24.0 * 120.0;
            v.format = format;
            v.scene_hours = Some(1.0);
            v
        };
        run_example(&spec, &out, &opts).unwrap();
        // the folder finds its events file
        let events = read_event_file(&out).unwrap();
        fitted.push(fit_events(&events, None, &FitRun::default()).unwrap());
    }
    assert_eq!(fitted[0], fitted[1]);
    let f = &fitted[0];
    assert!((f.span_h - 24.0 * 120.0).abs() < 1.0, "{}", f.span_h);
    let etch = f.keys.iter().find(|k| k.fit.key == "ETCH").unwrap();
    let (shape, r) = (etch.fit.shape_ci95.unwrap(), etch.fit.restoration_ci95.unwrap());
    assert!(shape[0] <= 3.0 && 3.0 <= shape[1], "{etch:?}");
    assert!(r[0] <= 0.5 && 0.5 <= r[1], "{etch:?}");
    assert!(etch.fit.ageing_p.unwrap() < 0.05, "{etch:?}");
    assert_eq!(etch.down.pm_h, Some(1.0));
    // the PM plan runs on the times seen
    let plan = etch.plan.as_ref().unwrap();
    assert!(matches!(plan.advice, PmAdvice::Pm | PmAdvice::NoGain), "{plan:?}");
    // groups without PMs get no plan unless a PM's hours are given
    let litho = f.keys.iter().find(|k| k.fit.key == "LITHO").unwrap();
    assert!(litho.down.pms == 0 && litho.plan.is_none());
}

#[test]
fn given_hours_plan_every_group_and_no_plan_plans_none() {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("out");
    let opts = {
        let mut v = Options::default();
        v.horizon_h = 24.0 * 30.0;
        v.scene_hours = Some(1.0);
        v
    };
    run_example(&spec(dir.path()), &out, &opts).unwrap();
    let events = read_event_file(&out.join("events.jsonl")).unwrap();
    let given = FitRun::default().with(|r| {
        r.mttr_h = Some(4.0);
        r.pm_h = Some(1.0);
        r.cycles = 500;
    });
    let f = fit_events(&events, None, &given).unwrap();
    assert!(f.keys.iter().all(|k| k.plan.is_some()));
    let none = fit_events(&events, None, &FitRun::default().with(|r| r.plan = false)).unwrap();
    assert!(none.keys.iter().all(|k| k.plan.is_none()));
    assert_eq!(f.keys.iter().map(|k| &k.fit).collect::<Vec<_>>(), none.keys.iter().map(|k| &k.fit).collect::<Vec<_>>());
    // chosen per key: every key compares the four readings and plans with its clock
    let chosen = fit_events(&events, None, &FitRun::default().with(|r| r.select = true)).unwrap();
    for k in &chosen.keys {
        let c = k.chosen.as_ref().unwrap();
        assert_eq!((k.candidates.len(), k.pm_clock), (4, c.pm_clock), "{k:?}");
    }
    assert!(f.keys.iter().all(|k| k.chosen.is_none() && k.candidates.is_empty()));
    // a known restoration for one key: only its two clocks at it
    let key = chosen.keys[0].fit.key.clone();
    let known = FitRun::default().with(|r| {
        r.select = true;
        r.fit.restorations.insert(key.clone(), 0.25);
    });
    let k = fit_events(&events, None, &known).unwrap();
    for (a, b) in k.keys.iter().zip(&chosen.keys) {
        if a.fit.key == key {
            assert!(a.candidates.iter().all(|c| c.fixed_restoration == Some(0.25)), "{a:?}");
            assert_eq!(a.candidates.len(), 2);
        } else {
            assert_eq!(a, b);
        }
    }
    // plans: the known restoration, unless one is planned for the key
    let planned = |f: &dyn Fn(&mut FitRun)| {
        let run = FitRun::default().with(|r| {
            r.mttr_h = Some(4.0);
            r.pm_h = Some(1.0);
            r.cycles = 200;
            r.fit.restorations.insert(key.clone(), 0.25);
            f(r);
        });
        fit_events(&events, None, &run)
    };
    let restoration_of = |f: &wafertwin_cli::Fitted, k: &str| {
        f.keys.iter().find(|x| x.fit.key == k).unwrap().plan.as_ref().unwrap().restoration
    };
    let other = chosen.keys[1].fit.key.clone();
    let p = planned(&|_| {}).unwrap();
    assert_eq!(restoration_of(&p, &key), 0.25);
    let p = planned(&|r| r.plan_restoration = Some(0.5)).unwrap();
    assert_eq!((restoration_of(&p, &key), restoration_of(&p, &other)), (0.5, 0.5));
    let p = planned(&|r| {
        r.plan_restoration = Some(0.5);
        r.plan_restorations.insert(key.clone(), 0.75);
    })
    .unwrap();
    assert_eq!((restoration_of(&p, &key), restoration_of(&p, &other)), (0.75, 0.5));
    let err = planned(&|r| _ = r.plan_restorations.insert("nowhere".into(), 0.5)).unwrap_err();
    assert!(err.to_string().contains("nowhere"), "{err}");
}

#[test]
fn a_log_with_damaged_tools_gives_the_equipment_it_came_from() {
    let dir = tempfile::tempdir().unwrap();
    let mut s: Value = serde_json::from_str(&std::fs::read_to_string(spec(dir.path())).unwrap()).unwrap();
    for eq in s["equipment"].as_array_mut().unwrap() {
        if eq["id"] == "ETCH" {
            eq["major_failure"] = json!({"probability": 0.6, "mttr_h": 40.0, "from_age_h": 40.0});
        }
    }
    let path = dir.path().join("worn.json");
    std::fs::write(&path, s.to_string()).unwrap();
    let out = dir.path().join("out");
    let opts = {
        let mut v = Options::default();
        v.horizon_h = 24.0 * 240.0;
        v.format = Format::Parquet;
        v.stream = true;
        v.alarms_apart = true;
        v.sensor_period_min = 1440.0;
        v.scene_hours = Some(1.0);
        v
    };
    run_example(&path, &out, &opts).unwrap();
    // the ages count from the PMs' restoration: known, as a fitted one shifts the start age
    let run = FitRun::default().with(|r| {
        r.plan = false;
        r.fit.restorations.insert("ETCH".into(), 0.5);
    });
    let fitted = fit_events(&read_event_file(&out).unwrap(), None, &run).unwrap();
    let eq = fitted_equipment(&path, &fitted, run.alpha, Bound::Fitted).unwrap();
    let fit = &fitted.keys.iter().find(|k| k.fit.key == "ETCH").unwrap().fit;
    let m = fit.repairs.as_ref().unwrap().major.as_ref().unwrap();
    let within = |[a, b]: [f64; 2], x: f64| a <= x && x <= b;
    assert!(within(m.probability_ci95, 0.6) && within(m.mttr_ci95, 40.0), "{m:?}");
    assert!(within(m.from_age_ci95.unwrap(), 40.0), "{m:?}");
    let etch = &eq["ETCH"];
    assert_eq!(etch.major_failure.as_ref().unwrap().from_age_h, m.from_age_h);
    assert!((etch.mtbf_h.unwrap() / 40.0 - 1.0).abs() < 0.15, "{etch:?}");
    assert_eq!(etch.pm[0].restoration, fit.restoration);
    assert!(eq.iter().all(|(id, e)| id == "ETCH" || e.major_failure.is_none()), "{eq:?}");
    // the ends of what the log leaves open differ in the major failures only
    for (bound, end) in [(Bound::Low, 0), (Bound::High, 1)] {
        let mut at = fitted_equipment(&path, &fitted, run.alpha, bound).unwrap();
        let major = at["ETCH"].major_failure.clone().unwrap();
        assert_eq!((major.probability, major.mttr_h), m.at(bound));
        // the two errors add up as independent ones, each within its own interval
        let (p, h) = ((m.probability_ci95[end] / m.probability).ln(), (m.mttr_ci95[end] / m.mttr_h).ln());
        let cost = (major.probability * major.mttr_h / (m.probability * m.mttr_h)).ln();
        assert!((cost.abs() - p.hypot(h)).abs() < 0.01 && (cost < 0.0) == (end == 0), "{cost} {p} {h}");
        assert!(within(m.probability_ci95, major.probability) && within(m.mttr_ci95, major.mttr_h));
        assert_eq!(major.from_age_h, m.from_age_h);
        at.get_mut("ETCH").unwrap().major_failure.clone_from(&etch.major_failure);
        assert_eq!(at, eq);
    }
    // the repair hours given: only how often they come is left open, with --select too
    for select in [false, true] {
        let known = run.clone().with(|r| {
            r.select = select;
            r.fit.major_mttr_h.insert("ETCH".into(), 40.0);
        });
        let fitted = fit_events(&read_event_file(&out).unwrap(), None, &known).unwrap();
        for (bound, end) in [(Bound::Low, 0), (Bound::High, 1)] {
            let at = fitted_equipment(&path, &fitted, run.alpha, bound).unwrap();
            let m = fitted.keys.iter().find(|k| k.fit.key == "ETCH").unwrap().fit.repairs.clone().unwrap().major;
            let v = at["ETCH"].major_failure.as_ref().unwrap();
            assert_eq!((v.probability, v.mttr_h), (m.unwrap().probability_ci95[end], 40.0));
        }
    }
    // keys that are no equipment types
    let map = read_event_file(&out)
        .unwrap()
        .into_iter()
        .filter_map(|e| e.tool_id.clone())
        .map(|t| (t.to_string(), "x".into()));
    let other =
        fit_events(&read_event_file(&out).unwrap(), Some(&map.collect()), &FitRun::default().with(|r| r.plan = false))
            .unwrap();
    assert!(fitted_equipment(&path, &other, 0.05, Bound::Fitted).unwrap_err().to_string().contains("equipment type"));
}

#[test]
fn several_logs_give_one_fit_per_key() {
    let dir = tempfile::tempdir().unwrap();
    let spec = spec(dir.path());
    let outs = [(1, Format::Text), (2, Format::Parquet), (3, Format::Parquet)].map(|(seed, format)| {
        let out = dir.path().join(format!("run-{seed}"));
        let opts = {
            let mut v = Options::default();
            v.horizon_h = 24.0 * 90.0;
            v.seed = seed;
            v.format = format;
            v.sensor_period_min = 1440.0;
            v.scene_hours = Some(1.0);
            v
        };
        run_example(&spec, &out, &opts).unwrap();
        out
    });
    let logs = outs.clone().map(|out| read_failure_log(&out).unwrap());
    let run = FitRun::default().with(|r| r.cycles = 500);
    let single = outs.map(|out| {
        let events = read_event_file(&out).unwrap();
        (FailureLog::of(&events), fit_events(&events, None, &run).unwrap())
    });
    let outs_of = |i: usize| dir.path().join(format!("run-{}", i + 1));
    // read event by event: the same log, the same fit
    for (log, (of, fit)) in logs.iter().zip(&single) {
        assert_eq!(log, of);
        assert_eq!(&fit_logs(std::slice::from_ref(log), None, &run).unwrap(), fit);
    }
    // a run from the last one's end on, as the next year: a tool in both is one
    let years = logs[..2].iter().cloned().reduce(|a, b| a.then(b).unwrap()).unwrap();
    let years = fit_logs(&[years], None, &run).unwrap();
    assert_eq!((years.logs, years.events), (2, single[..2].iter().map(|s| s.1.events).sum()));
    for (i, k) in years.keys.iter().enumerate() {
        assert_eq!(k.fit.tools, single[0].1.keys[i].fit.tools);
        assert_eq!(k.fit.failures, single[..2].iter().map(|s| s.1.keys[i].fit.failures).sum::<usize>());
    }
    // the same on the command line: --then joins, without it the logs stay apart
    let fit = |args: &[&std::ffi::OsStr]| {
        let json = dir.path().join("fit.json");
        let out = std::process::Command::new(env!("CARGO_BIN_EXE_wafertwin"))
            .arg("fit")
            .args(args)
            .args(["--no-plan".as_ref(), "--out".as_ref(), json.as_os_str()])
            .output()
            .unwrap();
        let text = std::fs::read_to_string(&json).unwrap_or_default();
        (out.status.success(), text, String::from_utf8_lossy(&out.stderr).into_owned())
    };
    let [a, b] = [outs_of(0), outs_of(1)].map(|p| p.into_os_string());
    let (ok, text, _) = fit(&[&a, "--then".as_ref(), &b]);
    let json: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert!(ok && json["logs"] == 2);
    for (i, k) in years.keys.iter().enumerate() {
        assert_eq!(json["keys"][i]["fit"], serde_json::to_value(&k.fit).unwrap());
    }
    // the ages of its tools where the log begins, or not known
    let write = |name: &str, text: &str| {
        let p = dir.path().join(name);
        std::fs::write(&p, text).unwrap();
        p.into_os_string()
    };
    let etch = |text: &str| {
        let json: serde_json::Value = serde_json::from_str(text).unwrap();
        let fit = json["keys"].as_array().unwrap().iter().map(|k| &k["fit"]).find(|f| f["key"] == "ETCH").unwrap();
        (fit["failures"].as_u64().unwrap(), fit["failures_left_out"].as_u64(), fit["shape"].as_f64().unwrap())
    };
    let plain = etch(&fit(&[&a]).1);
    let used = etch(&fit(&[&a, "--in-use".as_ref()]).1);
    assert!(plain.1.is_none() && used.1.unwrap() > 0 && used.0 + used.1.unwrap() == plain.0, "{plain:?} {used:?}");
    let ages = write("ages.json", r#"{"ETCH-01": 30.0}"#);
    let aged = etch(&fit(&[&a, "--start-ages".as_ref(), &ages]).1);
    assert!(aged.0 == plain.0 && aged.2 != plain.2);
    for (text, wrong) in [(r#"{"ETCH-99": 3.0}"#, "no tool \"ETCH-99\""), (r#"{"ETCH-01": -3.0}"#, "age of ETCH-01")] {
        let (ok, _, message) = fit(&[&a, "--start-ages".as_ref(), &write("wrong.json", text)]);
        assert!(!ok && message.contains(wrong), "{message}");
    }
    // the runs begin with new tools, which show no other age
    assert!(years.start_p.is_some_and(|p| p > 0.01), "{:?}", years.start_p);
    assert!(!fit(&[&a, "--in-use".as_ref()]).1.contains("start_p"));
    // in service for the first 50 days only
    let service = write("service.json", r#"{"ETCH-01": {"to_h": 1200}}"#);
    let short = etch(&fit(&[&a, "--service".as_ref(), &service]).1);
    assert!(short.0 < plain.0, "{plain:?} {short:?}");
    let wrong = write("wrong.json", r#"{"ETCH-01": {"from_h": 9, "to_h": 3}}"#);
    let (ok, _, message) = fit(&[&a, "--service".as_ref(), &wrong]);
    assert!(!ok && message.contains("from_h must be below to_h"), "{message}");
    assert!(years.silent.is_empty(), "{:?}", years.silent);
    // ETCH-01 is gone before the second year: a draft per log, to be given back as it is
    let without = |name: &str, run: &std::ffi::OsStr, until_h: f64| {
        let events = read_event_file(Path::new(run)).unwrap();
        let left = events.iter().filter(|e| e.tool_id.as_deref() != Some("ETCH-01") || e.t <= until_h * 60.0);
        write(name, &left.map(|e| serde_json::to_string(e).unwrap() + "\n").collect::<String>())
    };
    let (gone_a, gone_b) = (without("gone-a.jsonl", &a, 2100.0), without("gone-b.jsonl", &b, -1.0));
    let path = |name: &str| dir.path().join(name).into_os_string();
    let (then, draft, service) = ("--then".as_ref(), "--service-draft".as_ref(), "--service".as_ref());
    let (ok, text, _) = fit(&[&gone_a, then, &gone_b, &a, draft, &path("draft.json")]);
    let gone: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert!(ok && gone["silent"].as_array().unwrap().len() == 1 && gone["silent"][0]["tool"] == "ETCH-01");
    let read = |name: &str| -> serde_json::Value {
        serde_json::from_str(&std::fs::read_to_string(dir.path().join(name)).unwrap()).unwrap()
    };
    assert_eq!(read("draft.1.json"), json!({"ETCH-01": {"to_h": gone["silent"][0]["to_h"]}}));
    assert_eq!(read("draft.2.json"), json!({}));
    let (one, two) = (path("draft.1.json"), path("draft.2.json"));
    let (ok, text, message) =
        fit(&[&gone_a, then, &gone_b, &a, service, &one, service, &one, service, &two, draft, &path("none.json")]);
    let served: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert!(ok && served.get("silent").is_none(), "{message}");
    assert!(!dir.path().join("none.1.json").exists());
    assert_eq!(etch(&text).0, etch(&gone.to_string()).0);
    let ran = |v: &serde_json::Value| {
        let keys = v["keys"].as_array().unwrap();
        keys.iter().find(|k| k["fit"]["key"] == "ETCH").unwrap()["fit"]["exposure_h"].as_f64().unwrap()
    };
    assert!(ran(&served) < ran(&gone) - 24.0);
    // one that is there is not written over, and a tool of no log is still told
    let (ok, _, message) = fit(&[&gone_a, then, &gone_b, &a, draft, &path("draft.json")]);
    assert!(!ok && message.contains("is there already"), "{message}");
    let (ok, _, message) = fit(&[&gone_a, then, &gone_b, service, &write("no.json", r#"{"ETCH-99": {"to_h": 9}}"#)]);
    assert!(!ok && message.contains("no tool \"ETCH-99\""), "{message}");
    // the tools of a run fail alike; one read as another type stands out there
    assert!(years.often.is_empty(), "{:?}", years.often);
    let tools = ["ETCH", "FURNACE", "LITHO", "IMPLANT", "CVD", "CMP", "WET", "METRO"];
    let of: serde_json::Map<String, serde_json::Value> = tools
        .iter()
        .flat_map(|g| (1..=9).map(move |i| (format!("{g}-{i:02}"), json!(if *g == "ETCH" { "LITHO" } else { g }))))
        .collect();
    let of = write("key_of.json", &serde_json::Value::Object(of).to_string());
    let mixed: serde_json::Value = serde_json::from_str(&fit(&[&a, "--key-of".as_ref(), &of]).1).unwrap();
    let often = mixed["often"].as_array().unwrap();
    assert!(!often.is_empty() && often.iter().all(|t| t["tool"].as_str().unwrap().starts_with("ETCH")), "{often:?}");
    let split: serde_json::Value =
        serde_json::from_str(&fit(&[&a, "--key-of".as_ref(), &of, "--set-apart".as_ref()]).1).unwrap();
    let own: Vec<_> = split["keys"].as_array().unwrap().iter().filter(|k| k["fit"]["apart"].is_object()).collect();
    assert!(own.len() >= often.len() && split["often"].as_array().unwrap().len() == own.len());
    assert!(own.iter().all(|k| k["fit"]["key"].as_str().unwrap().starts_with("LITHO/ETCH") && k["down"]["tools"] == 1));
    let (ok, _, message) = fit(&["--then".as_ref(), &b]);
    assert!(!ok && message.contains("--then follows"), "{message}");
    let all = fit_logs(&logs, None, &run).unwrap();
    assert_eq!((all.logs, all.events), (3, single.iter().map(|s| s.1.events).sum()));
    let width = |k: &wafertwin_cli::KeyFit| k.fit.shape_ci95.map(|[a, b]| b - a).unwrap();
    for (i, k) in all.keys.iter().enumerate() {
        let ones: Vec<_> = single.iter().map(|s| &s.1.keys[i]).collect();
        assert!(ones.iter().all(|o| o.fit.key == k.fit.key && o.fit.agreement.is_none()));
        assert_eq!(k.fit.failures, ones.iter().map(|o| o.fit.failures).sum::<usize>());
        assert_eq!(k.down.repairs, ones.iter().map(|o| o.down.repairs).sum::<usize>());
        if k.fit.key == "ETCH" {
            assert!(ones.iter().all(|o| width(k) < width(o)), "{k:?}");
            assert!(k.fit.shape_ci95.unwrap()[0] <= 3.0 && 3.0 <= k.fit.shape_ci95.unwrap()[1], "{k:?}");
            assert_eq!(k.fit.agreement.as_ref().unwrap().logs.len(), 3);
        }
    }
}

#[test]
fn a_group_is_planned_for_with_its_load_and_pms_as_seen() {
    let dir = tempfile::tempdir().unwrap();
    let spec = spec(dir.path());
    let run = |stagger: bool| {
        let out = dir.path().join(format!("{stagger}"));
        let opts = Options::default().with(|o| {
            o.horizon_h = 24.0 * 60.0;
            o.format = Format::Parquet;
            o.sensor_period_min = 1440.0;
            o.scene_hours = Some(1.0);
            o.pm_stagger = stagger;
        });
        run_example(&spec, &out, &opts).unwrap();
        out
    };
    let plan_of = |out: &Path, pms: Option<GroupPms>| {
        let r = FitRun::default().with(|r| {
            r.plan_group = pms;
            r.cycles = 1000;
        });
        let fitted = fit_events(&read_event_file(out).unwrap(), None, &r).unwrap();
        let k = fitted.keys.into_iter().find(|k| k.fit.key == "ETCH").unwrap();
        (k.plan.unwrap(), k.down)
    };
    let (together, spread) = (run(false), run(true));
    assert!(plan_of(&together, None).0.group.is_none());
    let (plan, down) = plan_of(&together, Some(GroupPms::Seen));
    let g = plan.group.unwrap();
    assert!(g.together && plan.wait_h.is_some());
    assert_eq!((g.tools as usize, Some(g.load), Some(g.job_h)), (down.tools, down.load, down.job_h));
    assert_eq!(Some(g.variation), down.variation);
    // the line's own numbers: kpis.json has the share of the time in PROD
    let kpis: Value = serde_json::from_str(&std::fs::read_to_string(together.join("kpis.json")).unwrap()).unwrap();
    let etch = kpis["groups"].as_array().unwrap().iter().find(|g| g["tool_group"] == "ETCH").unwrap();
    assert!((etch["utilization"].as_f64().unwrap() - g.load).abs() < 0.01, "{etch} {g:?}");
    // spread PMs are seen as such, and either can be planned for
    assert!(!plan_of(&spread, Some(GroupPms::Seen)).0.group.unwrap().together);
    assert!(plan_of(&spread, Some(GroupPms::Together)).0.group.unwrap().together);
    assert!(!plan_of(&together, Some(GroupPms::Staggered)).0.group.unwrap().together);

    let cli = |args: &[&str]| {
        std::process::Command::new(env!("CARGO_BIN_EXE_wafertwin"))
            .arg("fit")
            .arg(&together)
            .args(args)
            .output()
            .unwrap()
    };
    let out = cli(&["--plan-group", "staggered", "--cycles", "1000"]);
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success() && text.contains("3 tools, load") && text.contains("PMs spread: wait"),
        "{text}{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(!cli(&["--plan-group", "apart"]).status.success());
    assert!(!cli(&["--plan-group", "seen", "--no-plan"]).status.success());
}
