//! `improve_line`: a tool more or shorter setups, paired by seed.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use wafertwin_cli::{
    Cause, Control, DowntimeOptions, Gain, ImproveOptions, Lever, Options, PriceCase, Tuning, downtime_costs,
    improve_line, parse_combo, tune_release_with,
};

/// The mini fab with LITHO steps alternating between setup states A and B
/// (30 min a change).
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
fn levers_parse() {
    assert_eq!("tool".parse::<Lever>(), Ok(Lever::Tool));
    assert_eq!("setups".parse::<Lever>(), Ok(Lever::Setups(0.5)));
    assert_eq!("setups:0.25".parse::<Lever>(), Ok(Lever::Setups(0.25)));
    assert_eq!(Lever::Setups(0.25).name(), "setups:0.25");
    assert!("setups:-1".parse::<Lever>().is_err());
    assert!("setups:x".parse::<Lever>().is_err());
    assert!("tools".parse::<Lever>().is_err());
    assert_eq!("repairs".parse::<Lever>(), Ok(Lever::Repairs(0.5)));
    assert_eq!("pm:0.25".parse::<Lever>(), Ok(Lever::Pm(0.25)));
    assert_eq!(Lever::Pm(0.25).name(), "pm:0.25");
    assert_eq!("setups:0".parse::<Lever>(), Ok(Lever::Setups(0.0)));
    assert!("pm:0".parse::<Lever>().is_err());
    assert!("repairs:0".parse::<Lever>().is_err());
    for (text, lever) in [
        ("failures:0.25", Lever::Failures(0.25)),
        ("failures:0", Lever::Failures(0.0)),
        ("scrap:0.25", Lever::Scrap(0.25)),
        ("scrap:0", Lever::Scrap(0.0)),
    ] {
        assert_eq!(text.parse::<Lever>(), Ok(lever));
        assert_eq!(lever.name(), text);
    }
    assert_eq!("failures".parse::<Lever>(), Ok(Lever::Failures(0.5)));
    assert_eq!("scrap".parse::<Lever>(), Ok(Lever::Scrap(0.5)));
    assert!("failures:-1".parse::<Lever>().is_err() && "scrap:x".parse::<Lever>().is_err());
    let split = |parts, extra_h| Lever::Split { parts, extra_h };
    for (text, lever) in [("split:2", split(2, 0.0)), ("split:4:0.5", split(4, 0.5))] {
        assert_eq!(text.parse::<Lever>(), Ok(lever));
        assert_eq!(lever.name(), text);
    }
    assert_eq!("split".parse::<Lever>(), Ok(split(2, 0.0)));
    for bad in ["split:1", "split:2:-1", "split:2:x", "split:2.5", "split:2:1:1", "splits"] {
        assert!(bad.parse::<Lever>().is_err(), "{bad}");
    }
}

/// The mini fab with `pm` on ETCH.
fn etch_pm(dir: &Path, name: &str, pm: Value, drift: Option<Value>) -> PathBuf {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/minifab/fabspec.json");
    let mut spec: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    for eq in spec["equipment"].as_array_mut().unwrap() {
        if eq["id"] == "ETCH" {
            eq["pm"] = pm.clone();
            if let Some(d) = &drift {
                eq["drift"] = d.clone();
            }
        }
    }
    let out = dir.join(name);
    std::fs::write(&out, spec.to_string()).unwrap();
    out
}

#[test]
fn split_pms_are_shorter_and_as_much_more_frequent() {
    let dir = tempfile::tempdir().unwrap();
    let whole = json!([
        {"name": "clean", "every_h": 24.0, "duration_h": 6.0, "duration_offset_h": 1.0, "first_h": 12.0,
         "restoration": 0.75},
        {"name": "wafers", "every_wafers": 1001, "duration_h": 4.0},
        {"name": "new", "every_h": 90.0, "duration_h": 3.0, "as_good_as_new": true}
    ]);
    // as if written so, with half an hour more for each part
    let share = 501.0 / 1001.0;
    let parts = json!([
        {"name": "clean", "every_h": 12.0, "duration_h": 3.5, "duration_offset_h": 0.5, "first_h": 6.0,
         "restoration": 0.5},
        {"name": "wafers", "every_wafers": 501, "duration_h": 4.0 * share + 0.5},
        {"name": "new", "every_h": 90.0, "duration_h": 3.0, "as_good_as_new": true}
    ]);
    let options = ImproveOptions::default().with(|o| {
        o.types = vec!["ETCH".into()];
        o.levers = vec!["split:2:0.5".parse().unwrap(), Lever::Pm(0.5)];
        // given either way round, the split comes last
        o.combos = vec![
            parse_combo("ETCH=split:2:0.5+ETCH=pm:0.5").unwrap(),
            parse_combo("ETCH=pm:0.5+ETCH=split:2:0.5").unwrap(),
        ];
        o.seeds = 2;
    });
    let given = improve_line(&etch_pm(dir.path(), "whole.json", whole.clone(), None), &opts(), &options, &mut |_| {});
    let given = given.unwrap();
    let written =
        improve_line(&etch_pm(dir.path(), "parts.json", parts, None), &opts(), &options, &mut |_| {}).unwrap();
    let split = given.gains.iter().find(|g| g.lever.kind() == "split").unwrap();
    assert_eq!(split.runs, written.baseline);
    assert_ne!(split.runs, given.baseline);
    assert_eq!(given.combos[0].runs, given.combos[1].runs);
    // nothing to split: a PM that renews, or one on a drifting tool
    let refused = |name: &str, pm: Value, drift: Option<Value>| {
        let only = options.clone().with(|o| {
            o.levers.truncate(1);
            o.combos.clear();
        });
        let err = improve_line(&etch_pm(dir.path(), name, pm, drift), &opts(), &only, &mut |_| {}).unwrap_err();
        assert!(err.to_string().contains("no lever applies"), "{err}");
    };
    refused("new.json", json!([whole[2]]), None);
    refused("drift.json", json!([whole[1]]), Some(json!({"rework_per_day": 0.01})));
}

#[test]
fn half_of_a_long_pm_twice_as_often_holds_lots_up_less() {
    let dir = tempfile::tempdir().unwrap();
    let pm = json!([{"name": "clean", "every_h": 72.0, "duration_h": 12.0}]);
    let options = ImproveOptions::default().with(|o| {
        o.types = vec!["ETCH".into()];
        o.levers = ["split:2", "split:4", "split:4:4"].iter().map(|l| l.parse().unwrap()).collect();
        o.seeds = 6;
    });
    let spec = etch_pm(dir.path(), "long.json", pm, None);
    let mut o = opts();
    o.horizon_h = 24.0 * 60.0;
    let d = improve_line(&spec, &o, &options, &mut |_| {}).unwrap();
    let saved = |l: &str| d.gains.iter().find(|g| g.lever.name() == l).unwrap().cycle_time_h.unwrap();
    assert!(saved("split:4") > saved("split:2") && saved("split:2") > 0.0);
    // four hours more a part, 28 h down for 12: no gain left
    assert!(saved("split:4:4") < saved("split:4"));
}

/// The mini fab with a PM on ETCH, 2 h every 8 h (a quarter of its time).
fn pm_spec(dir: &Path) -> PathBuf {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/minifab/fabspec.json");
    let mut spec: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    for eq in spec["equipment"].as_array_mut().unwrap() {
        if eq["id"] == "ETCH" {
            eq["pm"] = json!([{"name": "clean", "every_h": 8.0, "duration_h": 2.0}]);
        }
    }
    let out = dir.join("pm.json");
    std::fs::write(&out, spec.to_string()).unwrap();
    out
}

#[test]
fn shorter_pms_and_repairs_are_weighed_where_the_type_has_them() {
    let dir = tempfile::tempdir().unwrap();
    let spec = pm_spec(dir.path());
    let options = ImproveOptions::default().with(|o| {
        o.types = vec!["ETCH".into(), "FURNACE".into()];
        o.levers = vec![Lever::Pm(0.5), Lever::Repairs(0.5)];
    });
    let d = improve_line(&spec, &opts(), &options, &mut |_| {}).unwrap();
    let mut cases: Vec<(String, String)> = d.gains.iter().map(|g| (g.lever.name(), g.type_id.clone())).collect();
    cases.sort();
    // a PM only on ETCH, failures on both
    assert_eq!(
        cases,
        [
            ("pm:0.5".into(), "ETCH".into()),
            ("repairs:0.5".into(), "ETCH".into()),
            ("repairs:0.5".into(), "FURNACE".into())
        ]
    );
    // ETCH spends a quarter of its time in PM: halving it shows
    let pm = d.gains.iter().find(|g| matches!(g.lever, Lever::Pm(_))).unwrap();
    assert!(pm.cycle_time_h.unwrap() > 0.0, "{pm:?}");
}

#[test]
fn a_tool_more_and_shorter_setups_are_weighed_on_the_same_seeds() {
    let dir = tempfile::tempdir().unwrap();
    let spec = setup_spec(dir.path());
    let mut seen: Vec<Gain> = Vec::new();
    let options = ImproveOptions::default().with(|o| o.types = vec!["LITHO".into(), "FURNACE".into()]);
    let d = improve_line(&spec, &opts(), &options, &mut |g| seen.push(g.clone())).unwrap();
    assert_eq!(seen.len(), d.gains.len());
    // a tool and repairs for both types, setups only on LITHO, no PMs
    let mut cases: Vec<(String, &str)> = d.gains.iter().map(|g| (g.lever.name(), g.type_id.as_str())).collect();
    cases.sort();
    let want = [
        ("repairs:0.5", "FURNACE"),
        ("repairs:0.5", "LITHO"),
        ("setups:0.5", "LITHO"),
        ("tool", "FURNACE"),
        ("tool", "LITHO"),
    ];
    assert_eq!(cases, want.map(|(l, t)| (l.to_string(), t)));
    for g in &d.gains {
        assert_eq!(g.runs.iter().map(|r| r.seed).collect::<Vec<_>>(), [0, 1, 2]);
    }
    // most cycle time first
    let ct: Vec<f64> = d.gains.iter().map(|g| g.cycle_time_h.unwrap()).collect();
    assert!(ct.windows(2).all(|w| w[0] >= w[1]), "{ct:?}");
    // LITHO with setups under FIFO is the bottleneck: a tool more helps
    // (a furnace more does not: it only feeds LITHO faster)
    let litho = d.gains.iter().find(|g| g.type_id == "LITHO" && g.lever == Lever::Tool).unwrap();
    assert!(litho.cycle_time_h.unwrap() > 0.0 && litho.shipped > 0.0, "{litho:?}");
    // the setups halved save time
    let setups = d.gains.iter().find(|g| matches!(g.lever, Lever::Setups(_))).unwrap();
    assert!(setups.cycle_time_h.unwrap() > 0.0, "{setups:?}");
}

#[test]
fn setups_scaled_to_nothing_cost_what_downtime_says_they_cost() {
    let dir = tempfile::tempdir().unwrap();
    let spec = setup_spec(dir.path());
    let options = ImproveOptions::default().with(|o| {
        o.types = vec!["LITHO".into()];
        o.levers = vec![Lever::Setups(0.0)];
    });
    let d = improve_line(&spec, &opts(), &options, &mut |_| {}).unwrap();
    let cost = downtime_costs(
        &spec,
        &opts(),
        &DowntimeOptions::default().with(|o| {
            o.types = vec!["LITHO".into()];
            o.causes = vec![Cause::Setups];
        }),
        &mut |_| {},
    )
    .unwrap();
    assert_eq!(d.baseline, cost.baseline);
    assert_eq!(d.gains[0].runs, cost.costs[0].runs);
}

#[test]
fn no_failures_cost_what_downtime_says_they_cost() {
    let dir = tempfile::tempdir().unwrap();
    let spec = pm_spec(dir.path());
    let types = vec!["ETCH".to_string()];
    let options = ImproveOptions::default().with(|o| {
        o.types = types.clone();
        // nothing of ETCH is scrapped, so there is no scrap to cut
        o.levers = vec![Lever::Failures(0.0), Lever::Scrap(0.5)];
    });
    let d = improve_line(&spec, &opts(), &options, &mut |_| {}).unwrap();
    let causes = DowntimeOptions::default().with(|o| {
        o.types = types;
        o.causes = vec![Cause::Failures];
    });
    let cost = downtime_costs(&spec, &opts(), &causes, &mut |_| {}).unwrap();
    assert_eq!(d.gains.len(), 1);
    assert_eq!(d.gains[0].runs, cost.costs[0].runs);
}

#[test]
fn unknown_types_and_types_without_setups_are_refused() {
    let dir = tempfile::tempdir().unwrap();
    let spec = setup_spec(dir.path());
    let unknown = ImproveOptions::default().with(|o| o.types = vec!["NOPE".into()]);
    let e = improve_line(&spec, &opts(), &unknown, &mut |_| {}).unwrap_err().to_string();
    assert!(e.contains("NOPE"), "{e}");
    let no_setups = ImproveOptions::default().with(|o| {
        o.types = vec!["FURNACE".into()];
        o.levers = vec![Lever::Setups(0.5)];
    });
    let e = improve_line(&spec, &opts(), &no_setups, &mut |_| {}).unwrap_err().to_string();
    assert!(e.contains("no lever"), "{e}");
    let none = ImproveOptions::default().with(|o| o.seeds = 0);
    assert!(improve_line(&spec, &opts(), &none, &mut |_| {}).is_err());
}

#[test]
fn combinations_are_weighed_against_their_parts_alone() {
    let dir = tempfile::tempdir().unwrap();
    let spec = setup_spec(dir.path());
    let options = ImproveOptions::default().with(|o| {
        o.combos = vec![
            parse_combo("LITHO=tool+LITHO=setups").unwrap(),
            parse_combo("LITHO=setups").unwrap(),
            parse_combo("LITHO=tool+LITHO=tool").unwrap(),
        ];
    });
    let d = improve_line(&spec, &opts(), &options, &mut |_| {}).unwrap();
    // only the parts run alone, once each
    let mut alone: Vec<String> = d.gains.iter().map(|g| g.lever.name()).collect();
    alone.sort();
    assert_eq!(alone, ["setups:0.5", "tool"]);
    assert_eq!(d.combos.len(), 3);
    let gain = |name: &str| d.gains.iter().find(|g| g.lever.name() == name).unwrap();
    let (tool, setups) = (gain("tool"), gain("setups:0.5"));
    // a one-part combination is its part
    let one = &d.combos[1];
    assert_eq!(one.runs, setups.runs);
    assert_eq!(one.interaction_h, Some(0.0));
    // together minus parts, per seed
    let both = &d.combos[0];
    assert_eq!(both.parts, [("LITHO".to_string(), Lever::Tool), ("LITHO".to_string(), Lever::Setups(0.5))]);
    let sum = tool.cycle_time_h.unwrap() + setups.cycle_time_h.unwrap();
    assert!((both.parts_cycle_time_h.unwrap() - sum).abs() < 1e-9);
    assert!((both.interaction_h.unwrap() - (both.cycle_time_h.unwrap() - sum)).abs() < 1e-9);
    assert!(both.interaction_ci95.is_some());
    // two tools more: the second adds less than the first
    let two = &d.combos[2];
    assert!(two.cycle_time_h.unwrap() > tool.cycle_time_h.unwrap() && two.interaction_h.unwrap() < 0.0, "{two:?}");
}

#[test]
fn combinations_are_checked() {
    assert!(parse_combo("LITHO").is_err());
    assert!(parse_combo("LITHO=fast").is_err());
    assert_eq!(parse_combo(" A = pm:0.25 ").unwrap(), [("A".to_string(), Lever::Pm(0.25))]);
    let dir = tempfile::tempdir().unwrap();
    let spec = setup_spec(dir.path());
    for (combo, msg) in [("FURNACE=setups", "changes nothing"), ("NOPE=tool", "NOPE")] {
        let options = ImproveOptions::default().with(|o| o.combos = vec![parse_combo(combo).unwrap()]);
        let e = improve_line(&spec, &opts(), &options, &mut |_| {}).unwrap_err().to_string();
        assert!(e.contains(msg), "{e}");
    }
}

#[test]
fn the_greedy_build_stacks_clear_gains_and_keeps_what_adds() {
    let dir = tempfile::tempdir().unwrap();
    let spec = setup_spec(dir.path());
    let options = ImproveOptions::default().with(|o| {
        o.types = vec!["LITHO".into(), "ETCH".into(), "FURNACE".into()];
        o.levers = vec![Lever::Tool, Lever::Setups(0.0)];
        o.greedy = 3;
    });
    let d = improve_line(&spec, &opts(), &options, &mut |_| {}).unwrap();
    let clear: Vec<&Gain> = d.gains.iter().filter(|g| g.cycle_time_h.unwrap() > g.cycle_time_ci95.unwrap()).collect();
    assert!(!clear.is_empty());
    // tried in the order of the gains alone, only the clear ones
    let tried: Vec<(String, Lever)> = d.greedy.iter().map(|g| g.part.clone()).collect();
    let order: Vec<(String, Lever)> = clear.iter().map(|g| (g.type_id.clone(), g.lever)).take(tried.len()).collect();
    assert_eq!(tried, order);
    // the first on top of nothing is the lever alone, the same runs
    assert_eq!(d.greedy[0].runs, clear[0].runs);
    assert!(d.greedy[0].kept);
    // the set's gain is the gains added up, step by kept step
    let mut set = 0.0;
    for g in &d.greedy {
        let (added, hw) = (g.added_h.unwrap(), g.added_ci95.unwrap());
        assert_eq!(g.kept, added > hw);
        assert!((g.cycle_time_h.unwrap() - (set + added)).abs() < 1e-9);
        if g.kept {
            set += added;
        }
    }
    assert!(d.greedy_set().len() <= 3);
    // off by default
    let d = improve_line(&spec, &opts(), &options.clone().with(|o| o.greedy = 0), &mut |_| {}).unwrap();
    assert!(d.greedy.is_empty());
}

#[test]
fn costs_order_the_greedy_build_and_a_budget_caps_it() {
    let dir = tempfile::tempdir().unwrap();
    let spec = setup_spec(dir.path());
    let base = ImproveOptions::default().with(|o| {
        o.types = vec!["LITHO".into(), "ETCH".into(), "FURNACE".into()];
        o.levers = vec![Lever::Tool, Lever::Setups(0.0)];
        o.greedy = 3;
        o.costs = [("tool".to_string(), 10.0), ("setups".to_string(), 1.0), ("LITHO=tool".to_string(), 4.0)].into();
    });
    let d = improve_line(&spec, &opts(), &base, &mut |_| {}).unwrap();
    let cost = |ty: &str, l: Lever| match (ty, l) {
        ("LITHO", Lever::Tool) => 4.0,
        (_, Lever::Tool) => 10.0,
        _ => 1.0,
    };
    // tried by gain per cost, each step carrying its cost
    let per: Vec<f64> = d
        .greedy
        .iter()
        .map(|g| {
            let gain = d.gains.iter().find(|x| (x.type_id.clone(), x.lever) == g.part).unwrap();
            gain.cycle_time_h.unwrap() / cost(&g.part.0, g.part.1)
        })
        .collect();
    assert!(per.windows(2).all(|w| w[0] >= w[1]), "{per:?}");
    for g in &d.greedy {
        assert_eq!(g.cost, Some(cost(&g.part.0, g.part.1)));
    }
    let kept: f64 = d.greedy.iter().filter(|g| g.kept).map(|g| g.cost.unwrap()).sum();
    assert_eq!(d.greedy_cost(), kept);
    // a budget below a tool's cost tries no tool
    let capped = improve_line(&spec, &opts(), &base.clone().with(|o| o.budget = Some(3.0)), &mut |_| {}).unwrap();
    assert!(!capped.greedy.is_empty());
    assert!(capped.greedy.iter().all(|g| g.part.1 != Lever::Tool));
    assert!(capped.greedy_cost() <= 3.0);
    // checked before the runs
    let refused = |f: &dyn Fn(&mut ImproveOptions)| {
        let mut o = base.clone();
        f(&mut o);
        improve_line(&spec, &opts(), &o, &mut |_| {}).unwrap_err().to_string()
    };
    assert!(
        refused(&|o| {
            o.costs.remove("setups");
        })
        .contains("no cost for")
    );
    assert!(refused(&|o| o.greedy = 0).contains("costs need the greedy build"));
    assert!(
        refused(&|o| {
            o.costs.insert("LITHO=tools".into(), 1.0);
        })
        .contains("cost LITHO=tools")
    );
    assert!(
        refused(&|o| {
            o.costs.insert("NOPE=tool".into(), 1.0);
        })
        .contains("NOPE")
    );
    assert!(
        refused(&|o| {
            o.costs.insert("pm".into(), -1.0);
        })
        .contains("not a cost")
    );
    assert!(
        refused(&|o| {
            o.costs.clear();
            o.budget = Some(1.0);
        })
        .contains("a budget needs costs")
    );
}

#[test]
fn the_release_limit_is_searched_again_with_the_set() {
    let dir = tempfile::tempdir().unwrap();
    let spec = setup_spec(dir.path());
    let tuning = Tuning::default().with(|t| {
        t.control = Control::Workload;
        t.seeds = 2;
    });
    let options = ImproveOptions::default().with(|o| {
        o.types = vec!["LITHO".into()];
        o.levers = vec![Lever::Setups(0.0)];
        o.seeds = 2;
        o.greedy = 1;
        o.tune = Some(tuning.clone());
    });
    let d = improve_line(&spec, &opts(), &options, &mut |_| {}).unwrap();
    let t = d.tuned.as_ref().unwrap();
    // as given: what `tune` finds on the same seeds
    let alone = tune_release_with(&spec, &opts(), &tuning, &mut |_| {}).unwrap();
    assert_eq!(t.given, alone);
    // with the set: its run without control is the greedy set's
    assert!(d.greedy[0].kept);
    assert_eq!(t.with_set.trials[0].runs, d.greedy[0].runs);
    // every feasible limit ships on each seed what the line as given ships less 1 % of its mean
    let none = &t.given.trials[0].runs;
    let mean = none.iter().map(|r| r.shipped as f64).sum::<f64>() / none.len() as f64;
    for trial in t.with_set.trials.iter().filter(|x| x.feasible) {
        let gap: f64 =
            trial.runs.iter().zip(none).map(|(r, b)| r.shipped as f64 - (b.shipped as f64 - 0.01 * mean)).sum();
        assert!(gap >= 0.0);
    }
    let (saved, _) = t.lead_time_saved().unwrap();
    let mean_lead = |x: &wafertwin_cli::Trial| x.lead_time_h.unwrap();
    assert!((saved - (mean_lead(&t.given.best) - mean_lead(&t.with_set.best))).abs() < 1e-9);
    // needs the greedy build
    let err = improve_line(&spec, &opts(), &options.clone().with(|o| o.greedy = 0), &mut |_| {}).unwrap_err();
    assert!(err.to_string().contains("needs the greedy build"));
}

#[test]
fn a_base_set_is_the_line_as_given() {
    let dir = tempfile::tempdir().unwrap();
    let spec = setup_spec(dir.path());
    // without a base: the tool alone and with shorter setups on top
    let plain = ImproveOptions::default().with(|o| {
        o.combos = vec![parse_combo("LITHO=tool").unwrap(), parse_combo("LITHO=tool+LITHO=setups").unwrap()];
    });
    let p = improve_line(&spec, &opts(), &plain, &mut |_| {}).unwrap();
    // with the tool as base: the line as given has it, setups gain on top of it
    let based = ImproveOptions::default().with(|o| {
        o.base = parse_combo("LITHO=tool").unwrap();
        o.combos = vec![parse_combo("LITHO=setups").unwrap()];
    });
    let b = improve_line(&spec, &opts(), &based, &mut |_| {}).unwrap();
    assert_eq!(b.baseline, p.combos[0].runs);
    assert_eq!(b.combos[0].runs, p.combos[1].runs);
    // a second tool on the base adds a tool to the one already added
    let twice = ImproveOptions::default().with(|o| {
        o.base = parse_combo("LITHO=tool").unwrap();
        o.combos = vec![parse_combo("LITHO=tool").unwrap()];
    });
    let t = improve_line(&spec, &opts(), &twice, &mut |_| {}).unwrap();
    let both = ImproveOptions::default().with(|o| o.combos = vec![parse_combo("LITHO=tool+LITHO=tool").unwrap()]);
    let two = improve_line(&spec, &opts(), &both, &mut |_| {}).unwrap();
    assert_eq!(t.combos[0].runs, two.combos[0].runs);
    for (base, msg) in [("FURNACE=setups", "changes nothing"), ("NOPE=tool", "NOPE")] {
        let options = ImproveOptions::default().with(|o| {
            o.base = parse_combo(base).unwrap();
            o.combos = vec![parse_combo("LITHO=tool").unwrap()];
        });
        let e = improve_line(&spec, &opts(), &options, &mut |_| {}).unwrap_err().to_string();
        assert!(e.contains(msg) && e.contains("base"), "{e}");
    }
}

#[test]
fn the_shipped_objective_ranks_and_builds_by_lots() {
    let dir = tempfile::tempdir().unwrap();
    let spec = setup_spec(dir.path());
    let mut loaded = opts();
    loaded.release_factor = 1.4;
    let options = ImproveOptions::default().with(|o| {
        o.types = vec!["LITHO".into(), "FURNACE".into(), "ETCH".into()];
        o.levers = vec![Lever::Tool];
        o.seeds = 3;
        o.greedy = 3;
        o.objective = "shipped".parse().unwrap();
    });
    let d = improve_line(&spec, &loaded, &options, &mut |_| {}).unwrap();
    // most lots first
    for w in d.gains.windows(2) {
        assert!(w[0].shipped >= w[1].shipped, "{} {}", w[0].shipped, w[1].shipped);
    }
    assert!(!d.greedy.is_empty());
    for g in &d.greedy {
        let clear = g.added_shipped > g.added_shipped_ci95.unwrap_or(0.0);
        assert_eq!(g.kept, clear, "{g:?}");
    }
    assert!("fast".parse::<wafertwin_cli::Objective>().is_err());
    assert_eq!("shipped-first".parse::<wafertwin_cli::Objective>().unwrap().name(), "shipped-first");
}

#[test]
fn lots_first_builds_on_with_what_saves_hours() {
    let dir = tempfile::tempdir().unwrap();
    let spec = setup_spec(dir.path());
    let mut o = opts();
    o.horizon_h = 24.0 * 30.0;
    let build = |objective: &str, seeds: u32, costs: &[(&str, f64)]| {
        let options = ImproveOptions::default().with(|x| {
            x.costs = costs.iter().map(|(k, c)| ((*k).to_string(), *c)).collect();
            x.types = ["LITHO", "ETCH", "FURNACE", "WET", "CVD", "IMPLANT"].map(String::from).to_vec();
            x.levers = vec![Lever::Tool, Lever::Setups(0.0), Lever::Repairs(0.5)];
            x.seeds = seeds;
            x.greedy = 6;
            x.refine = 3;
            x.objective = objective.parse().unwrap();
        });
        improve_line(&spec, &o, &options, &mut |_| {})
    };
    let (lots, first) = (build("shipped", 6, &[]).unwrap(), build("shipped-first", 6, &[]).unwrap());
    // clearly more lots first, by lots; then by hours; clearly fewer last
    let key = |g: &wafertwin_cli::Gain| match g.shipped_ci95.unwrap() {
        ci if g.shipped.abs() > ci => (g.shipped.signum(), g.shipped),
        _ => (0.0, g.cycle_time_h.unwrap()),
    };
    assert!(first.gains.windows(2).all(|w| key(&w[0]) >= key(&w[1])));
    assert!(key(&first.gains[0]).0 > 0.0, "the test needs a lever that clearly ships more");
    for g in &first.greedy {
        let (more, ci) = (g.added_shipped, g.added_shipped_ci95.unwrap());
        let hours = g.added_h.unwrap() > g.added_ci95.unwrap();
        assert_eq!(g.kept, more > ci || (more.abs() <= ci && more >= 0.0 && hours), "{g:?}");
    }
    // the lots alone stop where hours are still to gain
    let (a, b) = (lots.greedy_set(), first.greedy_set());
    assert!(a.iter().all(|x| b.contains(x)) && b.len() > a.len(), "{a:?} {b:?}");
    // with costs: by hours per cost, whatever the lots
    let costs = [("tool", 10.0), ("setups", 2.0), ("repairs", 2.0)];
    let priced = build("shipped-first", 6, &costs).unwrap();
    let per = |s: &wafertwin_cli::GreedyStep| {
        let g = priced.gains.iter().find(|g| (&g.type_id, g.lever) == (&s.part.0, s.part.1)).unwrap();
        g.cycle_time_h.unwrap() / s.cost.unwrap()
    };
    assert!(priced.greedy.len() > 1 && priced.greedy.windows(2).all(|w| per(&w[0]) >= per(&w[1])));
    assert!(build("shipped-first", 1, &[]).unwrap_err().to_string().contains("two seeds"));
}

#[test]
fn an_hour_worth_some_lots_adds_both_up() {
    let dir = tempfile::tempdir().unwrap();
    let spec = setup_spec(dir.path());
    let mut o = opts();
    o.horizon_h = 24.0 * 30.0;
    let costs = [("tool", 10.0), ("setups", 2.0), ("repairs", 2.0)];
    let build = |objective: &str| {
        let options = ImproveOptions::default().with(|x| {
            x.costs = costs.iter().map(|(k, c)| ((*k).to_string(), *c)).collect();
            x.types = ["LITHO", "ETCH", "FURNACE", "WET", "CVD", "IMPLANT"].map(String::from).to_vec();
            x.levers = vec![Lever::Tool, Lever::Setups(0.0), Lever::Repairs(0.5)];
            x.seeds = 6;
            x.max_seeds = 12;
            x.greedy = 6;
            x.objective = objective.parse().unwrap();
        });
        improve_line(&spec, &o, &options, &mut |_| {}).unwrap()
    };
    let d = build("worth:3");
    // the sum, its interval from the seeds' own sums
    let sums = |with: &[wafertwin_cli::Run], than: &[wafertwin_cli::Run]| -> (f64, f64) {
        let ds: Vec<f64> = with
            .iter()
            .zip(than)
            .map(|(w, t)| {
                w.shipped as f64 - t.shipped as f64 + 3.0 * (t.cycle_time_h.unwrap() - w.cycle_time_h.unwrap())
            })
            .collect();
        let n = ds.len() as f64;
        let mean = ds.iter().sum::<f64>() / n;
        (mean, (ds.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / (n - 1.0) / n).sqrt())
    };
    for g in &d.gains {
        let (mean, se) = sums(&g.runs, &d.baseline);
        assert!((g.worth.unwrap() - mean).abs() < 1e-6);
        assert!((g.shipped + 3.0 * g.cycle_time_h.unwrap() - mean).abs() < 1e-6);
        // Student's t, 5 degrees of freedom
        assert!((g.worth_ci95.unwrap() - 2.571 * se).abs() < 1e-3 * se + 1e-9, "{g:?}");
    }
    assert!(d.gains.windows(2).all(|w| w[0].worth.unwrap() >= w[1].worth.unwrap()));
    // tried by worth per cost, kept when clearly worth something
    let per = |s: &wafertwin_cli::GreedyStep| {
        let g = d.gains.iter().find(|g| (&g.type_id, g.lever) == (&s.part.0, s.part.1)).unwrap();
        g.worth.unwrap() / s.cost.unwrap()
    };
    assert!(d.greedy.len() > 1 && d.greedy.windows(2).all(|w| per(&w[0]) >= per(&w[1])));
    for g in &d.greedy {
        let (more, ci) = (g.added_worth.unwrap(), g.added_worth_ci95.unwrap());
        assert_eq!(g.kept, more > ci, "{g:?}");
        assert!(more.abs() > ci || g.runs.len() == 12, "{g:?}");
    }
    // an hour worth a great many lots: the hours alone; worth next to nothing:
    // the lots, then what ships the very same lots on every seed, in less time
    let steps = |d: &wafertwin_cli::Improvement| -> Vec<_> {
        d.greedy.iter().map(|g| (g.part.clone(), g.kept, g.runs.clone())).collect()
    };
    let (lots, hours) = (build("shipped"), build("cycle-time"));
    let few = build("worth:1e-9");
    let n = lots.greedy.len();
    assert_eq!(steps(&few)[..n], steps(&lots));
    for g in few.greedy[n..].iter().filter(|g| g.kept) {
        assert!(g.added_shipped == 0.0 && g.added_shipped_ci95 == Some(0.0) && g.added_h.unwrap() > 0.0, "{g:?}");
    }
    assert_eq!(steps(&build("worth:1e9")), steps(&hours));
    assert_ne!(steps(&lots), steps(&hours));
    assert!(lots.gains.iter().all(|g| g.worth.is_none()) && hours.greedy.iter().all(|g| g.added_worth.is_none()));
    for bad in ["worth", "worth:", "worth:0", "worth:-1", "worth:nan", "worth:inf", "worth:x"] {
        assert!(bad.parse::<wafertwin_cli::Objective>().is_err(), "{bad}");
    }
    let options = ImproveOptions::default().with(|x| x.objective = wafertwin_cli::Objective::Worth(f64::NAN));
    assert!(
        improve_line(&spec, &o, &options, &mut |_| {}).unwrap_err().to_string().contains("positive number of lots")
    );
}

#[test]
fn each_worth_of_an_hour_gets_its_set() {
    let dir = tempfile::tempdir().unwrap();
    // failures scrap lots: fewer cost no time but ship more
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/minifab/fabspec.json");
    let mut fab: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    for eq in fab["equipment"].as_array_mut().unwrap() {
        eq["scrap_on_failure"] = 1.0.into();
        if eq["id"] == "ETCH" {
            (eq["mtbf_h"], eq["mttr_h"]) = (30.0.into(), 0.5.into());
        }
    }
    let spec = dir.path().join("scrap.json");
    std::fs::write(&spec, fab.to_string()).unwrap();
    let mut o = opts();
    o.horizon_h = 24.0 * 30.0;
    let base = ImproveOptions::default().with(|x| {
        x.costs = [("tool", 2.0), ("scrap", 2.0)].map(|(k, c)| (k.to_string(), c)).into();
        x.types = ["LITHO", "ETCH", "IMPLANT"].map(String::from).to_vec();
        x.levers = vec![Lever::Tool, Lever::Scrap(0.0)];
        x.seeds = 4;
        x.greedy = 4;
        x.budget = Some(2.0);
    });
    let run = |f: &dyn Fn(&mut ImproveOptions)| improve_line(&spec, &o, &base.clone().with(|x| f(x)), &mut |_| {});
    let plain = run(&|x| x.confirm_seeds = 3).unwrap();
    let d = run(&|x| (x.confirm_seeds, x.worths) = (3, vec![1000.0, 0.01, 3.0, 0.01])).unwrap();
    // the build itself is unchanged
    assert!(plain.worths.is_empty());
    assert_eq!((&plain.gains, &plain.greedy, &plain.confirmed), (&d.gains, &d.greedy, &d.confirmed));
    // in order, each once
    assert_eq!(d.worths.iter().map(|p| p.worth).collect::<Vec<_>>(), [0.01, 3.0, 1000.0]);
    let value = |g: &wafertwin_cli::SetGain, w: f64| g.shipped + w * g.cycle_time_h.unwrap();
    for p in &d.worths {
        assert!(p.cost <= 2.0);
        let c = p.confirmed.as_ref().unwrap();
        assert_eq!(c.runs.iter().map(|r| r.seed).collect::<Vec<_>>(), [4, 5, 6]);
        assert!((p.value.unwrap().0 - value(&p.gain, p.worth)).abs() < 1e-6 * p.worth.max(1.0));
        assert!((p.confirmed_value.unwrap().0 - value(c, p.worth)).abs() < 1e-6 * p.worth.max(1.0));
        // no other worth has a better set for this one
        for q in &d.worths {
            assert!(value(&q.gain, p.worth) <= value(&p.gain, p.worth) + 1e-6 * p.worth.max(1.0));
        }
        // at least what the build for this worth alone finds
        let alone = run(&|x| x.objective = wafertwin_cli::Objective::Worth(p.worth)).unwrap();
        if p.own_build {
            assert_eq!(alone.greedy_set(), p.set);
        }
        let last = alone.greedy.iter().rfind(|g| g.kept).unwrap();
        assert!(last.shipped + p.worth * last.cycle_time_h.unwrap() <= p.value.unwrap().0 + 1e-6 * p.worth.max(1.0));
    }
    // the more an hour is worth, the more hours and the fewer lots, level in between
    let mut levels = 0;
    assert_ne!(d.worths[0].set, d.worths[2].set, "the test needs a trade-off");
    for w in d.worths.windows(2) {
        let g = &w[1].gain;
        assert!(g.more_h.unwrap() >= 0.0 && g.more_shipped <= 0.0, "{g:?}");
        match g.level_at() {
            Some(x) => {
                assert!(w[0].worth <= x && x <= w[1].worth, "{x}");
                assert!((value(&w[0].gain, x) - value(g, x)).abs() < 1e-6 * x.max(1.0));
            }
            None => assert!(g.more_shipped == 0.0 || g.more_h == Some(0.0)),
        }
        for (g, before) in [(g, &w[0].gain), (w[1].confirmed.as_ref().unwrap(), w[0].confirmed.as_ref().unwrap())] {
            // at an end of the interval the two sets' own 95 % interval touches 0
            let at = |x: f64| {
                let figure = |r: &wafertwin_cli::Run| Some(r.shipped as f64 - x * r.cycle_time_h?);
                wafertwin_cli::paired_difference(&before.runs, &g.runs, figure).unwrap()
            };
            assert_eq!(g.level_at().is_some(), g.level_ci95.is_some());
            let Some((low, high)) = g.level_ci95 else { continue };
            levels += 1;
            let level = g.level_at().unwrap();
            assert!(low <= level && high.is_none_or(|h| level <= h));
            for end in [Some(low).filter(|&l| l > 0.0), high].into_iter().flatten() {
                let (mean, hw) = at(end);
                assert!((mean.abs() - hw.unwrap()).abs() < 1e-6 * end.max(1.0), "{end}: {mean} +/- {hw:?}");
            }
            // open ends: the difference that does not tell the sets apart
            assert_eq!(low > 0.0, g.more_shipped.abs() > g.more_shipped_ci95.unwrap());
            assert_eq!(high.is_some(), g.more_h.unwrap().abs() > g.more_ci95.unwrap());
            assert_eq!(g.level_settled(), low > 0.0 && high.is_some());
        }
    }
    assert!(levels > 0, "the test needs a level");
    let err = |f: &dyn Fn(&mut ImproveOptions)| run(f).unwrap_err().to_string();
    assert!(err(&|x| (x.greedy, x.budget, x.worths) = (0, None, vec![1.0])).contains("need the greedy build"));
    assert!(err(&|x| x.worths = vec![1.0, 0.0]).contains("positive number of lots"));
}

#[test]
fn the_greedy_set_is_confirmed_on_later_seeds() {
    let dir = tempfile::tempdir().unwrap();
    let spec = setup_spec(dir.path());
    let options = ImproveOptions::default().with(|o| {
        o.types = vec!["LITHO".into(), "ETCH".into(), "FURNACE".into()];
        o.levers = vec![Lever::Tool, Lever::Setups(0.0)];
        o.greedy = 3;
        o.confirm_seeds = 4;
    });
    let d = improve_line(&spec, &opts(), &options, &mut |_| {}).unwrap();
    let c = d.confirmed.as_ref().unwrap();
    // the kept levers in their order, on the four seeds after the build's three
    assert_eq!(c.steps.iter().map(|g| g.part.clone()).collect::<Vec<_>>(), d.greedy_set());
    assert_eq!(c.baseline.iter().map(|r| r.seed).collect::<Vec<_>>(), [3, 4, 5, 6]);
    let mut set = 0.0;
    for g in &c.steps {
        let (added, hw) = (g.added_h.unwrap(), g.added_ci95.unwrap());
        assert_eq!(g.kept, added > hw);
        // each on top of all before it, confirmed or not
        set += added;
        assert!((g.cycle_time_h.unwrap() - set).abs() < 1e-9);
    }
    // the runs are those of the same levers pulled together on those seeds
    let mut later = opts();
    later.seed = 3;
    let combo = ImproveOptions::default().with(|o| {
        o.combos = vec![d.greedy_set()];
        o.seeds = 4;
    });
    let same = improve_line(&spec, &later, &combo, &mut |_| {}).unwrap();
    assert_eq!(same.baseline, c.baseline);
    assert_eq!(same.combos[0].runs, c.steps.last().unwrap().runs);
    // the build itself is unchanged, and confirming is off by default
    let mut plain = improve_line(&spec, &opts(), &options.clone().with(|o| o.confirm_seeds = 0), &mut |_| {}).unwrap();
    assert!(plain.confirmed.is_none());
    plain.confirmed.clone_from(&d.confirmed);
    assert_eq!(plain, d);
    for (n, greedy, what) in [(1, 3, "at least 2 seeds"), (4, 0, "needs the greedy build")] {
        let bad = options.clone().with(|o| {
            o.confirm_seeds = n;
            o.greedy = greedy;
        });
        let err = improve_line(&spec, &opts(), &bad, &mut |_| {}).unwrap_err();
        assert!(err.to_string().contains(what), "{err}");
    }
}

/// Three later seeds leave some kept levers unconfirmed; the set without
/// them is run again.
#[test]
fn levers_not_confirmed_are_left_out_of_the_trimmed_set() {
    let spec = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/minifab/fabspec.json");
    let mut trimmed = 0;
    for seed in [0, 200, 300] {
        let mut opts = opts();
        opts.seed = seed;
        let options = ImproveOptions::default().with(|o| {
            o.greedy = 4;
            o.confirm_seeds = 3;
        });
        let d = improve_line(&spec, &opts, &options, &mut |_| {}).unwrap();
        let Some(c) = d.confirmed else { continue };
        let all = c.set().len() == c.steps.len() || c.set().is_empty();
        assert_eq!(c.trimmed.is_none(), all);
        if let Some(t) = &c.trimmed {
            trimmed += 1;
            // what it saves and what it loses add up to the whole set's gain
            let whole = c.steps.last().unwrap();
            assert!((t.cycle_time_h.unwrap() + t.lost_h.unwrap() - whole.cycle_time_h.unwrap()).abs() < 1e-9);
            assert!((t.shipped + t.lost_shipped - whole.shipped).abs() < 1e-9);
            opts.seed += 3;
            let combo = ImproveOptions::default().with(|o| {
                o.combos = vec![c.set()];
                o.seeds = 3;
            });
            let same = improve_line(&spec, &opts, &combo, &mut |_| {}).unwrap();
            assert_eq!(same.combos[0].runs, t.runs);
        }
    }
    assert!(trimmed > 0);
}

#[test]
fn each_budget_gets_the_set_it_buys() {
    let dir = tempfile::tempdir().unwrap();
    let spec = setup_spec(dir.path());
    let base = ImproveOptions::default().with(|o| {
        o.types = vec!["LITHO".into(), "ETCH".into(), "FURNACE".into()];
        o.levers = vec![Lever::Tool, Lever::Setups(0.0)];
        o.greedy = 4;
        o.costs = [("tool".to_string(), 10.0), ("setups".to_string(), 1.0)].into();
        o.confirm_seeds = 2;
    });
    let options = base.clone().with(|o| o.budgets = vec![25.0, 0.5, 1.0, 11.0, 1.0]);
    let d = improve_line(&spec, &opts(), &options, &mut |_| {}).unwrap();
    // in order, each once
    assert_eq!(d.curve.iter().map(|p| p.budget).collect::<Vec<_>>(), [0.5, 1.0, 11.0, 25.0]);
    // nothing is affordable: the line as given
    let first = &d.curve[0];
    assert!(first.set.is_empty() && first.cost == 0.0 && first.cost.is_sign_positive());
    assert_eq!(first.gain.runs, d.baseline);
    assert_eq!(first.gain.cycle_time_h, Some(0.0));
    assert_eq!(d.curve[1].set, [("LITHO".to_string(), Lever::Setups(0.0))]);
    let mut sum = [0.0, 0.0];
    for p in &d.curve {
        assert!(p.cost <= p.budget);
        // never worse than the budget before; the steps add up
        assert!(p.gain.more_h.unwrap() >= 0.0);
        for (sum, g) in sum.iter_mut().zip([&p.gain, p.confirmed.as_ref().unwrap()]) {
            *sum += g.more_h.unwrap();
            assert!((g.cycle_time_h.unwrap() - *sum).abs() < 1e-9);
        }
        assert_eq!(p.confirmed.as_ref().unwrap().runs.iter().map(|r| r.seed).collect::<Vec<_>>(), [3, 4]);
        // what the build with that budget alone keeps, or the set before
        let alone = improve_line(&spec, &opts(), &base.clone().with(|o| o.budget = Some(p.budget)), &mut |_| {});
        let alone = alone.unwrap();
        if alone.greedy_set() == p.set {
            if let (Some(c), Some(q)) = (&alone.confirmed, &p.confirmed) {
                assert_eq!(c.steps.last().unwrap().runs, q.runs);
            }
        } else {
            let ct = alone.greedy.iter().rfind(|g| g.kept).and_then(|g| g.cycle_time_h).unwrap_or(0.0);
            assert!(ct < p.gain.cycle_time_h.unwrap());
        }
    }
    // the build itself is unchanged
    let plain = improve_line(&spec, &opts(), &base, &mut |_| {}).unwrap();
    assert!(plain.curve.is_empty());
    assert_eq!((plain.greedy, plain.confirmed), (d.greedy, d.confirmed));
    for (costs, budget, what) in [(false, 1.0, "a budget needs costs"), (true, -1.0, "not finite and at least 0")] {
        let bad = base.clone().with(|o| {
            o.budgets = vec![budget];
            if !costs {
                o.costs.clear();
            }
        });
        let err = improve_line(&spec, &opts(), &bad, &mut |_| {}).unwrap_err();
        assert!(err.to_string().contains(what), "{err}");
    }
}

#[test]
fn a_deeper_cut_takes_the_place_of_the_shallower_one() {
    let dir = tempfile::tempdir().unwrap();
    let spec = pm_spec(dir.path());
    let depths = [Lever::Pm(0.25), Lever::Pm(0.75), Lever::Pm(0.5)];
    let base = ImproveOptions::default().with(|o| {
        o.types = vec!["ETCH".into()];
        o.levers = depths.to_vec();
        o.seeds = 4;
        // one lever in the set: a deeper cut is no second one
        o.greedy = 1;
        o.costs = [("pm:0.75".to_string(), 1.0), ("pm:0.5".to_string(), 10.0), ("pm:0.25".to_string(), 100.0)].into();
        o.confirm_seeds = 3;
        o.budgets = vec![1.0, 10.0, 99.0, 100.0];
    });
    let d = improve_line(&spec, &opts(), &base, &mut |_| {}).unwrap();
    let alone = |l: Lever| d.gains.iter().find(|g| g.lever == l).unwrap();
    // dearer by far as they deepen: tried from the shallowest on
    assert_eq!(
        d.greedy.iter().map(|g| g.part.1).collect::<Vec<_>>(),
        [Lever::Pm(0.75), Lever::Pm(0.5), Lever::Pm(0.25)]
    );
    let mut held: Option<Lever> = None;
    for g in &d.greedy {
        // the cut alone, not on top of the one before
        assert_eq!(g.replaces, held);
        assert_eq!(g.runs, alone(g.part.1).runs);
        let before = held.map_or(0.0, |h| alone(h).cycle_time_h.unwrap());
        assert!((g.added_h.unwrap() - (g.cycle_time_h.unwrap() - before)).abs() < 1e-9);
        if g.kept {
            held = Some(g.part.1);
        }
    }
    let kept = d.greedy.iter().filter(|g| g.kept).count();
    assert!(kept >= 2, "the test needs a cut replaced");
    let last = d.greedy.iter().rfind(|g| g.kept).unwrap();
    // one lever, at its own cost alone
    assert_eq!(d.greedy_set(), std::slice::from_ref(&last.part));
    assert_eq!(d.greedy_cost(), last.cost.unwrap());
    // confirmed step by step, each against the depth before
    let c = d.confirmed.as_ref().unwrap();
    assert_eq!(c.steps.len(), kept);
    for (g, s) in c.steps.iter().zip(d.greedy.iter().filter(|g| g.kept)) {
        assert_eq!((&g.part, g.replaces, g.cost), (&s.part, s.replaces, s.cost));
    }
    assert_eq!(c.set(), c.steps.iter().rfind(|g| g.kept).map(|g| g.part.clone()).into_iter().collect::<Vec<_>>());
    // a budget buys the deepest cut it can pay whole
    assert_eq!(d.curve[0].set, [("ETCH".to_string(), Lever::Pm(0.75))]);
    for p in &d.curve {
        assert!(p.set.len() == 1 && p.cost <= p.budget);
        assert_eq!(p.gain.runs, alone(p.set[0].1).runs);
    }
    // without costs the most gain comes first, and no shallower cut after it
    let free = base.clone().with(|o| {
        o.costs.clear();
        o.budgets.clear();
        o.confirm_seeds = 0;
    });
    let d = improve_line(&spec, &opts(), &free, &mut |_| {}).unwrap();
    assert_eq!(d.greedy[0].part.1, d.gains[0].lever);
    assert!(d.greedy.windows(2).all(|w| !w[0].kept || w[1].replaces == Some(w[0].part.1)));
}

#[test]
fn the_sets_are_built_again_at_other_prices() {
    let dir = tempfile::tempdir().unwrap();
    let spec = setup_spec(dir.path());
    let base = ImproveOptions::default().with(|o| {
        o.types = vec!["LITHO".into(), "ETCH".into(), "FURNACE".into()];
        o.levers = vec![Lever::Tool, Lever::Setups(0.0), Lever::Setups(0.5)];
        o.greedy = 4;
        o.costs =
            [("tool".to_string(), 10.0), ("setups:0".to_string(), 4.0), ("LITHO=setups:0.5".to_string(), 1.0)].into();
        o.budgets = vec![1.0, 14.0];
        o.confirm_seeds = 2;
    });
    let options = base.clone().with(|o| o.price_factors = vec![0.5, 20.0]);
    let d = improve_line(&spec, &opts(), &options, &mut |_| {}).unwrap();
    let cases: Vec<_> = d.prices.iter().map(|p| (p.kind.as_str(), p.factor)).collect();
    assert_eq!(cases, [("tool", 0.5), ("tool", 20.0), ("setups", 0.5), ("setups", 20.0)]);
    for p in &d.prices {
        // at least as good as the build with these costs alone
        let k = |kind: &str| if p.kind == kind { p.factor } else { 1.0 };
        let alone = base.clone().with(|o| {
            o.confirm_seeds = 0;
            o.costs = [
                ("tool".to_string(), 10.0 * k("tool")),
                ("setups:0".to_string(), 4.0 * k("setups")),
                ("LITHO=setups:0.5".to_string(), k("setups")),
            ]
            .into();
        });
        let alone = improve_line(&spec, &opts(), &alone, &mut |_| {}).unwrap().curve;
        for (a, b) in alone.iter().zip(&p.curve) {
            assert!(b.cost <= b.budget && b.confirmed.is_none());
            assert!(b.gain.cycle_time_h >= a.gain.cycle_time_h);
            if b.own_build {
                assert_eq!((&a.set, a.cost), (&b.set, b.cost));
            }
        }
    }
    // no price leaves a better set, that it can pay, to another
    let price = |p: &PriceCase, set: &[(String, Lever)]| -> f64 {
        set.iter()
            .map(|(_, l)| {
                let c = match l {
                    Lever::Tool => 10.0,
                    Lever::Setups(0.5) => 1.0,
                    _ => 4.0,
                };
                if p.kind == l.kind() { c * p.factor } else { c }
            })
            .sum()
    };
    for p in &d.prices {
        for (b, other) in p
            .curve
            .iter()
            .flat_map(|b| d.prices.iter().flat_map(|q| &q.curve).chain(&d.curve).map(move |other| (b, other)))
        {
            assert!(price(p, &other.set) > b.budget || other.gain.cycle_time_h <= b.gain.cycle_time_h);
        }
    }
    // setups past every budget
    assert!(d.prices[3].curve.iter().all(|p| p.set.iter().all(|(_, l)| *l == Lever::Tool)));
    for (i, b) in d.curve.iter().enumerate() {
        let shares = d.price_shares(i);
        assert!(shares.windows(2).all(|w| w[0].cases >= w[1].cases));
        let mut bought = 0;
        for s in &shares {
            assert!(s.cases <= 5);
            assert_eq!(s.cases, s.levers.iter().map(|l| l.1).sum::<usize>());
            bought += s.cases;
        }
        let all: usize = b.set.len() + d.prices.iter().map(|p| p.curve[i].set.len()).sum::<usize>();
        assert_eq!(bought, all);
    }
    // the build itself is unchanged, and more builds only better a budget
    let plain = improve_line(&spec, &opts(), &base, &mut |_| {}).unwrap();
    assert_eq!((plain.confirmed, plain.greedy), (d.confirmed, d.greedy));
    assert!(plain.curve.iter().zip(&d.curve).all(|(a, b)| a.gain.cycle_time_h <= b.gain.cycle_time_h));
    assert!(plain.prices.is_empty());
    for (budgets, factor, what) in [(vec![], 2.0, "need budgets"), (vec![1.0], 0.0, "above 0")] {
        let bad = base.clone().with(|o| {
            o.budgets = budgets;
            o.price_factors = vec![factor];
        });
        let err = improve_line(&spec, &opts(), &bad, &mut |_| {}).unwrap_err();
        assert!(err.to_string().contains(what), "{err}");
    }
}

#[test]
fn merged_pms_stop_the_tool_less_often() {
    let merge = |window, saved_h| Lever::Merge { window, saved_h };
    for (text, lever) in [("merge:0.25:2", merge(0.25, 2.0)), ("merge:0:1", merge(0.0, 1.0))] {
        assert_eq!(text.parse::<Lever>(), Ok(lever));
        assert_eq!(lever.name(), text);
    }
    assert_eq!("merge".parse::<Lever>(), Ok(merge(0.2, 0.0)));
    for bad in ["merge:1", "merge:-0.1", "merge:0.2:-1", "merge:x", "merge:0.2:1:1", "merges"] {
        assert!(bad.parse::<Lever>().is_err(), "{bad}");
    }
    let dir = tempfile::tempdir().unwrap();
    let pm = json!([{"name": "weekly", "every_h": 56.0, "duration_h": 6.0},
                    {"name": "monthly", "every_h": 110.0, "duration_h": 10.0}]);
    let options = ImproveOptions::default().with(|o| {
        o.types = vec!["ETCH".into()];
        o.levers = ["merge:0.2:4", "merge:0.2"].iter().map(|l| l.parse().unwrap()).collect();
        o.seeds = 4;
        // the merge that gains more alone may take the other's place, never both
        o.greedy = 3;
    });
    let mut o = opts();
    o.horizon_h = 24.0 * 60.0;
    let d = improve_line(&etch_pm(dir.path(), "two.json", pm.clone(), None), &o, &options, &mut |_| {}).unwrap();
    let saved = |l: &str| d.gains.iter().find(|g| g.lever.name() == l).unwrap().cycle_time_h.unwrap();
    assert!(saved("merge:0.2:4") > saved("merge:0.2:0"));
    assert!(saved("merge:0.2:4") > 0.0);
    assert!(d.greedy_set().len() <= 1);
    // a single plan has nothing to merge with
    let err = improve_line(&etch_pm(dir.path(), "one.json", json!([pm[0]]), None), &o, &options, &mut |_| {});
    assert!(err.unwrap_err().to_string().contains("no lever applies"));
}

#[test]
fn a_long_pm_that_covers_the_short_ones_saves_some_of_them() {
    let cover = Lever::Cover { grace: 0.0 };
    for (text, lever) in [("cover", cover), ("cover:0.3", Lever::Cover { grace: 0.3 })] {
        assert_eq!(text.parse::<Lever>(), Ok(lever));
        assert_eq!(lever.name(), text);
    }
    for bad in ["cover:1", "cover:-0.1", "cover:x", "covers"] {
        assert!(bad.parse::<Lever>().is_err(), "{bad}");
    }
    let dir = tempfile::tempdir().unwrap();
    let mut pm = json!([{"name": "weekly", "every_h": 56.0, "duration_h": 8.0},
                        {"name": "monthly", "every_h": 110.0, "duration_h": 12.0}]);
    let options = ImproveOptions::default().with(|o| {
        o.types = vec!["ETCH".into()];
        o.levers = vec![cover];
        o.seeds = 4;
    });
    let mut o = opts();
    o.horizon_h = 24.0 * 60.0;
    let by_lever = improve_line(&etch_pm(dir.path(), "two.json", pm.clone(), None), &o, &options, &mut |_| {}).unwrap();
    let g = &by_lever.gains[0];
    assert!(g.cycle_time_h.unwrap() > 0.0, "{g:?}");
    // a spec that says so runs the same, and leaves the lever nothing to do
    pm[1]["covers"] = json!(["weekly"]);
    let spec = etch_pm(dir.path(), "covers.json", pm, None);
    let err = improve_line(&spec, &o, &options, &mut |_| {}).unwrap_err();
    assert!(err.to_string().contains("no lever applies"));
    let options = options.with(|o| o.levers = vec![Lever::Tool]);
    let by_spec = improve_line(&spec, &o, &options, &mut |_| {}).unwrap();
    let mean =
        |runs: &[wafertwin_cli::Run]| runs.iter().map(|r| r.cycle_time_h.unwrap()).sum::<f64>() / runs.len() as f64;
    let given = mean(&by_lever.baseline) - mean(&by_spec.baseline);
    assert!((given - g.cycle_time_h.unwrap()).abs() < 1e-9);
}

#[test]
fn refining_takes_back_levers_the_later_ones_made_needless() {
    let dir = tempfile::tempdir().unwrap();
    let spec = setup_spec(dir.path());
    let base = ImproveOptions::default().with(|o| {
        o.types = ["LITHO", "ETCH", "FURNACE", "WET", "CVD", "IMPLANT"].map(String::from).to_vec();
        o.levers = vec![Lever::Tool, Lever::Setups(0.0), Lever::Setups(0.5), Lever::Repairs(0.5)];
        o.seeds = 6;
        o.greedy = 6;
        o.confirm_seeds = 3;
        // the tools bought first, cheap setups after
        o.costs = [("repairs", 1.0), ("LITHO=tool", 1.0), ("tool", 9.0), ("setups", 5.0)]
            .map(|(k, c)| (k.to_string(), c))
            .into();
    });
    let mut o = opts();
    o.horizon_h = 24.0 * 30.0;
    let plain = improve_line(&spec, &o, &base, &mut |_| {}).unwrap();
    assert!(plain.refined.is_none());
    let d = improve_line(&spec, &o, &base.clone().with(|x| x.refine = 6), &mut |_| {}).unwrap();
    // the build itself is unchanged
    assert_eq!((&d.gains, &d.greedy, &d.confirmed), (&plain.gains, &plain.greedy, &plain.confirmed));
    let r = d.refined.as_ref().unwrap();
    let taken: Vec<_> = r.steps.iter().filter(|x| x.taken).collect();
    assert!(taken.iter().any(|x| x.removed.is_some() && x.added.is_none()), "the test needs a lever taken out");
    let ct = |g: &wafertwin_cli::SetGain| (g.more_h.unwrap(), g.more_ci95.unwrap());
    for x in &taken {
        let (more, ci) = ct(&x.gain);
        // less cost and no clear loss, or a clear gain
        assert!(-more <= ci || more > ci, "{x:?}");
        if x.added.is_none() {
            assert!(-more <= ci);
        }
    }
    // the last round's levers each clearly add, and no change is left
    let without: Vec<_> = r.steps.iter().filter(|x| x.added.is_none()).collect();
    let left = &without[without.len() - r.set.len()..];
    assert_eq!(left.iter().map(|x| x.removed.clone().unwrap()).collect::<Vec<_>>(), r.set);
    assert!(left.iter().all(|x| -ct(&x.gain).0 > ct(&x.gain).1));
    // each lever once
    assert!((1..r.set.len()).all(|i| !r.set[..i].contains(&r.set[i])));
    assert_eq!(r.gain.runs, taken[taken.len() - 1].gain.runs);
    assert_eq!(r.cost, taken[taken.len() - 1].cost);
    // on the later seeds, against the greedy set there
    let (c, whole) = (r.confirmed.as_ref().unwrap(), &d.confirmed.as_ref().unwrap().steps.last().unwrap().runs);
    assert_eq!(c.runs.iter().map(|r| r.seed).collect::<Vec<_>>(), [6, 7, 8]);
    let more: f64 = whole.iter().zip(&c.runs).map(|(a, b)| a.cycle_time_h.unwrap() - b.cycle_time_h.unwrap()).sum();
    assert!((c.more_h.unwrap() - more / 3.0).abs() < 1e-9);
    // the set's own runs, pulled as a combination
    let again = ImproveOptions::default().with(|x| {
        x.seeds = 6;
        x.combos = vec![r.set.clone()];
    });
    assert_eq!(improve_line(&spec, &o, &again, &mut |_| {}).unwrap().combos[0].runs, r.gain.runs);
    // one change at most
    let one = improve_line(&spec, &o, &base.clone().with(|x| x.refine = 1), &mut |_| {}).unwrap();
    assert_eq!(one.refined.unwrap().steps.iter().filter(|x| x.taken).count(), 1);
    let alone = ImproveOptions::default().with(|x| x.refine = 1);
    let err = improve_line(&spec, &o, &alone, &mut |_| {});
    assert!(err.unwrap_err().to_string().contains("needs the greedy build"));
}

#[test]
fn refining_checks_what_it_takes_out_on_more_seeds() {
    let dir = tempfile::tempdir().unwrap();
    let spec = setup_spec(dir.path());
    let base = ImproveOptions::default().with(|o| {
        o.types = ["LITHO", "ETCH", "FURNACE", "WET", "CVD", "IMPLANT"].map(String::from).to_vec();
        o.levers = vec![Lever::Tool, Lever::Setups(0.0), Lever::Setups(0.5), Lever::Repairs(0.5)];
        o.seeds = 3;
        o.greedy = 6;
        o.confirm_seeds = 2;
        o.refine = 6;
        o.costs = [("repairs", 1.0), ("LITHO=tool", 1.0), ("tool", 9.0), ("setups", 5.0)]
            .map(|(k, c)| (k.to_string(), c))
            .into();
    });
    let mut o = opts();
    o.horizon_h = 24.0 * 30.0;
    let plain = improve_line(&spec, &o, &base, &mut |_| {}).unwrap();
    let p = plain.refined.as_ref().unwrap();
    assert!(p.steps.iter().all(|x| x.checked.is_none()));
    let worse = |g: &wafertwin_cli::SetGain| -g.more_h.unwrap() > g.more_ci95.unwrap();
    let check = |seeds: u32| {
        let d = improve_line(&spec, &o, &base.clone().with(|x| x.refine_seeds = seeds), &mut |_| {}).unwrap();
        assert_eq!((&d.gains, &d.greedy, &d.confirmed), (&plain.gains, &plain.greedy, &plain.confirmed));
        let r = d.refined.unwrap();
        // the build's seeds, then those after the confirming ones
        let expected: Vec<u64> = (0..3).chain(5..u64::from(seeds) + 2).collect();
        for x in &r.steps {
            let Some(c) = &x.checked else {
                // a saver is taken only after its check
                assert!(!x.taken || x.gain.more_h.unwrap() > x.gain.more_ci95.unwrap(), "{x:?}");
                continue;
            };
            assert_eq!(c.runs.iter().map(|r| r.seed).collect::<Vec<_>>(), expected);
            assert_eq!(c.runs[..3], x.gain.runs);
            assert!(!worse(&x.gain) && x.taken != worse(c), "{x:?}");
        }
        r
    };
    // the LITHO tool, needless on 3 seeds and on 4, is not on 12
    let tool = ("LITHO".to_string(), Lever::Tool);
    assert!(!p.set.contains(&tool));
    assert_eq!(check(4).set, p.set);
    let r = check(12);
    assert!(r.set.contains(&tool));
    let x = r.steps.iter().find(|x| x.checked.is_some()).unwrap();
    assert!(x.removed.as_ref() == Some(&tool) && x.added.is_none() && !x.taken);
    let bad = |f: &dyn Fn(&mut ImproveOptions)| {
        improve_line(&spec, &o, &base.clone().with(|x| f(x)), &mut |_| {}).unwrap_err().to_string()
    };
    assert!(bad(&|x| x.refine_seeds = 3).contains("more seeds than the build's 3"));
    assert!(bad(&|x| (x.refine, x.refine_seeds) = (0, 12)).contains("need the refining"));
}

#[test]
fn an_unclear_step_gets_more_seeds() {
    let dir = tempfile::tempdir().unwrap();
    let spec = setup_spec(dir.path());
    let mut o = opts();
    o.horizon_h = 24.0 * 30.0;
    let base = ImproveOptions::default().with(|x| {
        x.types = ["LITHO", "ETCH", "FURNACE", "WET", "CVD", "IMPLANT"].map(String::from).to_vec();
        x.levers = vec![Lever::Tool, Lever::Setups(0.0), Lever::Repairs(0.5)];
        x.seeds = 3;
        x.greedy = 6;
        x.confirm_seeds = 2;
        x.costs = [("tool", 5.0), ("setups", 2.0), ("repairs", 1.0)].map(|(k, c)| (k.to_string(), c)).into();
    });
    let run = |f: &dyn Fn(&mut ImproveOptions)| improve_line(&spec, &o, &base.clone().with(|x| f(x)), &mut |_| {});
    for objective in ["cycle-time", "shipped", "shipped-first"] {
        let objective: wafertwin_cli::Objective = objective.parse().unwrap();
        let plain = run(&|x| x.objective = objective).unwrap();
        // no more than `seeds`: as without
        assert_eq!(run(&|x| (x.objective, x.max_seeds) = (objective, 3)).unwrap(), plain);
        let d = run(&|x| (x.objective, x.max_seeds) = (objective, 11)).unwrap();
        assert_eq!(d.gains, plain.gains);
        assert!(d.greedy.iter().any(|g| g.runs.len() > 3), "{objective:?}: the test needs an unclear step");
        for g in &d.greedy {
            let n = g.runs.len();
            assert!([3, 6, 9, 11].contains(&n));
            assert!(g.runs.iter().map(|r| r.seed).eq(0..n as u64));
            let lots = g.added_shipped.abs() > g.added_shipped_ci95.unwrap();
            let hours = g.added_h.unwrap().abs() > g.added_ci95.unwrap();
            let saves = g.added_shipped >= 0.0 && g.added_h.unwrap() > 0.0 && hours;
            let told = match objective.name() {
                "cycle-time" => hours,
                "shipped" => lots,
                _ => lots || saves,
            };
            assert!(told || n == 11, "{g:?}");
            assert!(told || !g.kept, "{g:?}");
        }
        // the first step as without, where the seeds told
        if d.greedy[0].runs.len() == 3 && objective.name() != "shipped-first" {
            assert_eq!(d.greedy[0], plain.greedy[0]);
        }
        // the confirming seeds are still unseen
        assert_eq!(d.confirmed.unwrap().baseline.iter().map(|r| r.seed).collect::<Vec<_>>(), [11, 12]);
    }
    // a budget's build reuses the runs; its gain is on the seeds of its set
    let d = run(&|x| (x.max_seeds, x.budgets) = (9, vec![3.0, 20.0])).unwrap();
    for p in &d.curve {
        assert!([3, 6, 9].contains(&p.gain.runs.len()), "{p:?}");
    }
    let err = |f: &dyn Fn(&mut ImproveOptions)| run(f).unwrap_err().to_string();
    assert!(err(&|x| (x.greedy, x.confirm_seeds, x.max_seeds) = (0, 0, 9)).contains("need the greedy build"));
    assert!(err(&|x| (x.refine, x.max_seeds) = (2, 9)).contains("up to 9 seeds"));
    let r = run(&|x| (x.refine, x.max_seeds, x.refine_seeds) = (2, 6, 7)).unwrap().refined.unwrap();
    for c in r.steps.iter().filter_map(|x| x.checked.as_ref()) {
        // the build's first seeds, then those after the confirming ones
        assert_eq!(c.runs.iter().map(|r| r.seed).collect::<Vec<_>>(), [0, 1, 2, 8, 9, 10, 11]);
    }
}

#[test]
fn the_levers_are_ranked_again_on_top_of_the_set() {
    let dir = tempfile::tempdir().unwrap();
    let spec = setup_spec(dir.path());
    let mut o = opts();
    o.horizon_h = 24.0 * 30.0;
    let costs = [("tool", 5.0), ("setups", 2.0), ("repairs", 1.0)];
    let cost = |l: Lever| costs.iter().find(|c| c.0 == l.kind()).unwrap().1;
    let base = ImproveOptions::default().with(|x| {
        x.types = ["LITHO", "ETCH", "FURNACE", "WET", "CVD", "IMPLANT"].map(String::from).to_vec();
        x.levers = vec![Lever::Tool, Lever::Setups(0.0), Lever::Repairs(0.1)];
        x.seeds = 5;
        x.greedy = 18;
    });
    let run = |f: &dyn Fn(&mut ImproveOptions)| improve_line(&spec, &o, &base.clone().with(|x| f(x)), &mut |_| {});
    let mut moved = 0;
    for (name, costed) in [("cycle-time", false), ("cycle-time", true), ("shipped", false), ("shipped-first", true)] {
        let with = |x: &mut ImproveOptions| {
            x.objective = name.parse().unwrap();
            if costed {
                x.costs = costs.iter().map(|(k, c)| ((*k).to_string(), *c)).collect();
            }
        };
        let plain = run(&|x| with(x)).unwrap();
        // one lever is no line
        assert_eq!(run(&|x| (with(x), x.rerank = 1).1).unwrap(), plain);
        let d = run(&|x| (with(x), x.rerank = 99).1).unwrap();
        assert_eq!(d.gains, plain.gains);
        let parts = |d: &wafertwin_cli::Improvement| d.greedy.iter().map(|g| g.part.clone()).collect::<Vec<_>>();
        moved += usize::from(parts(&d) != parts(&plain));
        // the same levers are tried, each once
        let sorted = |mut p: Vec<(String, Lever)>| {
            p.sort_by_key(|g| (g.0.clone(), g.1.name()));
            p
        };
        assert_eq!(sorted(parts(&d)), sorted(parts(&plain)));
        // each is the one that gains most on the line with the set before it
        let mut set: Vec<(String, Lever)> = Vec::new();
        for (k, step) in d.greedy.iter().enumerate() {
            if !set.is_empty() {
                let on = run(&|x| (x.base, x.greedy) = (set.clone(), 0)).unwrap();
                let value = |p: &(String, Lever)| {
                    let g = on.gains.iter().find(|g| (&g.type_id, g.lever) == (&p.0, p.1)).unwrap();
                    let gain = if name == "shipped" { g.shipped } else { g.cycle_time_h.unwrap() };
                    gain / if costed { cost(p.1) } else { 1.0 }
                };
                let best = d.greedy[k..].iter().map(|g| value(&g.part)).fold(f64::MIN, f64::max);
                assert!((value(&step.part) - best).abs() < 1e-9, "{name}: {:?} on {set:?}", step.part);
            }
            if step.kept {
                set.push(step.part.clone());
            }
        }
    }
    assert!(moved > 0, "the test needs levers that overlap");
    assert!(run(&|x| (x.greedy, x.rerank) = (0, 2)).unwrap_err().to_string().contains("need"));
}

#[test]
fn refining_trades_within_the_budget() {
    let dir = tempfile::tempdir().unwrap();
    let spec = setup_spec(dir.path());
    // the build buys the halving, most hours per cost, and then cannot pay
    // the tool beside it, which alone does more
    let options = ImproveOptions::default().with(|o| {
        o.types = vec!["LITHO".into()];
        o.levers = vec![Lever::Tool, Lever::Setups(0.5)];
        o.seeds = 6;
        o.greedy = 2;
        o.costs = [("tool".to_string(), 5.0), ("setups".to_string(), 1.0)].into();
        o.budget = Some(5.0);
        o.refine = 3;
    });
    let mut o = opts();
    o.horizon_h = 24.0 * 30.0;
    let d = improve_line(&spec, &o, &options, &mut |_| {}).unwrap();
    assert_eq!(d.greedy_set(), [("LITHO".to_string(), Lever::Setups(0.5))]);
    let r = d.refined.unwrap();
    assert_eq!(r.set, [("LITHO".to_string(), Lever::Tool)]);
    assert!(r.cost == 5.0 && r.gain.more_h.unwrap() > r.gain.more_ci95.unwrap());
    assert!(r.steps.iter().filter(|x| x.taken).all(|x| x.cost <= 5.0));
    assert!(r.confirmed.is_none());
}
