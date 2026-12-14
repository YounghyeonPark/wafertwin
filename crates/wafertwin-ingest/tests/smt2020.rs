//! The SMT2020 reader on a small synthetic workbook in the SMT2020 layout
//! (`tests/fixtures/smt2020_mini.xlsx`, made by `tests/fixtures/make_smt2020_mini.py`),
//! and on the real workbooks when `WAFERTWIN_SMT2020` names one or a folder of
//! them (they are not in the repository: no license).

use std::path::{Path, PathBuf};

use wafertwin_core::{Registry, ReleaseDist};
use wafertwin_ingest::smt2020::{self, MINUTES_PER_MONTH};
use wafertwin_ingest::{FabInputs, load};

fn mini() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/smt2020_mini.xlsx")
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-9 * b.abs().max(1.0)
}

#[test]
fn minutes_per_month_matches_capacity() {
    assert_eq!(MINUTES_PER_MONTH, f64::from(wafertwin_capacity::MINUTES_PER_MONTH));
}

#[test]
fn mini_workbook_converts() {
    let import = smt2020::read(&mini()).unwrap();
    let fab = FabInputs::from_raw(&import.spec).unwrap();

    // tool groups with fixed counts, one equipment type each
    let ids: Vec<&str> = fab.tool_groups.iter().map(|g| g.id.as_str()).collect();
    assert_eq!(ids, ["Diff_1", "Etch_1", "Litho_1", "Delay_1"]);
    assert_eq!(fab.tool_groups.iter().map(|g| g.count).collect::<Vec<_>>(), [2, 3, 2, 50]);
    // Setupavoidancerule -> ls, the other rules -> fifo
    let rules: Vec<&str> = fab.tool_groups.iter().map(|g| g.dispatch_rule.as_str()).collect();
    assert_eq!(rules, ["fifo", "fifo", "ls", "fifo"]);

    // breakdowns: Etch area event (MTTF 1 week, MTTR 60 min) and a tool-group event
    // on Litho_1 (MTTF 2 weeks, MTTR 2 h) merged with the Litho area one (1 week, 30 min)
    let etch = &fab.equipment["Etch_1"];
    assert!(close(etch.mtbf_h.unwrap(), 168.0) && close(etch.mttr_h.unwrap(), 1.0));
    let litho = &fab.equipment["Litho_1"];
    let rate = 1.0 / 10080.0 + 1.0 / 20160.0;
    assert!(close(litho.mtbf_h.unwrap(), 1.0 / rate / 60.0));
    assert!(close(litho.mttr_h.unwrap(), (30.0 / 10080.0 + 120.0 / 20160.0) / rate / 60.0));
    assert_eq!(fab.equipment["Delay_1"].mtbf_h, None);
    assert_eq!(fab.equipment["Delay_1"].footprint_m, smt2020::DELAY_FOOTPRINT_M);

    // steps: Batch (max 100 wafers / 25 = 4 lots), Wafer with and without cascading, Lot, hours
    let steps = &fab.routes["Route_A"].steps;
    let got: Vec<(&str, f64, u32, f64)> =
        steps.iter().map(|s| (s.id.as_str(), s.process_time_min, s.batch_size_lots, s.sampling_probability)).collect();
    let want = [
        ("Route_A-001", 300.0 + 2.0, 4, 1.0),      // batch, +1 min loading +1 unloading
        ("Route_A-002", 2.0 + 24.0 * 0.5, 1, 1.0), // cascading: first wafer + 24 intervals (no handling)
        ("Route_A-003", 25.0 * 1.5 + 2.0, 1, 1.0), // wafer by wafer
        ("Route_A-004", 90.0 + 2.0, 1, 0.4),       // lot, sampled at 40 %
        ("Route_A-005", 2.0 * 60.0, 1, 1.0),       // delay, in hours
    ];
    assert_eq!(got.len(), want.len());
    for ((id, t, b, p), (wid, wt, wb, wp)) in got.iter().zip(want) {
        assert_eq!((*id, *b, *p), (wid, wb, wp));
        assert!(close(*t, wt), "{id}: {t} vs {wt}");
    }
    assert_eq!(steps[0].name, "001_Diffusion");
    // uniform process times: only step 1 has an offset (15 min on the batch)
    let offsets: Vec<f64> = steps.iter().map(|s| s.process_time_offset_min).collect();
    assert_eq!(offsets, [15.0, 0.0, 0.0, 0.0, 0.0]);
    // setups: step 3 on change (15 min), step 4 before every job (10 min)
    let setups: Vec<(Option<&str>, f64, bool)> =
        steps.iter().map(|s| (s.setup.as_deref(), s.setup_min, s.setup_always)).collect();
    assert_eq!(
        setups,
        [
            (None, 0.0, false),
            (None, 0.0, false),
            (Some("SU2"), 15.0, false),
            (Some("SU1"), 10.0, true),
            (None, 0.0, false)
        ]
    );
    // the Setups sheet's changes between SU1 and SU2 go to Litho_1; SU9 is used by no step
    let litho = &fab.equipment["Litho_1"];
    let changes: Vec<(Option<&str>, &str, f64, u32)> =
        litho.setup_changes.iter().map(|c| (c.from.as_deref(), c.to.as_str(), c.setup_min, c.min_runs)).collect();
    assert_eq!(changes, [(Some("SU2"), "SU1", 7.0, 1), (Some("SU1"), "SU2", 12.0, 4)]);
    assert_eq!(litho.setup_min(Some("SU2"), "SU1", 10.0), 7.0);
    assert_eq!(litho.setup_min(None, "SU1", 10.0), 10.0);
    assert!(fab.equipment["Etch_1"].setup_changes.is_empty());

    // LTL dedication: step 4 runs on step 3's tool
    let ltl: Vec<Option<&str>> = steps.iter().map(|s| s.dedicated_to.as_deref()).collect();
    assert_eq!(ltl, [None, None, None, Some("Route_A-003"), None]);

    // rework: step 4 back to step 3 at 1.5 %; step 2's rework to step 9 names no step
    let rework: Vec<(f64, Option<&str>)> =
        steps.iter().map(|s| (s.rework_probability, s.rework_to.as_deref())).collect();
    assert_eq!(rework, [(0.0, None), (0.0, None), (0.0, None), (0.015, Some("Route_A-003")), (0.0, None)]);
    // critical queue times: step 3 to 4 (2 h, given at the start), step 4 to 5 (1 day, given at the end)
    let cqt: Vec<Option<(&str, f64)>> =
        steps.iter().map(|s| s.queue_time_limit.as_ref().map(|q| (q.to_step.as_str(), q.max_min))).collect();
    assert_eq!(cqt, [None, None, Some(("Route_A-004", 120.0)), Some(("Route_A-005", 1440.0)), None]);

    // products per lot type: WSPM from the interval, due flow factor from the due date
    let raw: f64 = want.iter().map(|w| w.1 * w.3).sum();
    let p = &fab.products;
    assert_eq!(p.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(), ["Regular_A", "Hot_A", "SuperHot_A"]);
    assert!(close(p[0].wafer_starts_per_month, 25.0 * MINUTES_PER_MONTH / 60.0));
    assert!(close(p[1].wafer_starts_per_month, 25.0 * MINUTES_PER_MONTH / (2.0 * 1440.0)));
    assert!(close(p[0].due_flow_factor, 10.0 * 1440.0 / raw), "{}", p[0].due_flow_factor);
    assert!(close(p[1].due_flow_factor, 2.0 * 1440.0 / raw));
    // priorities and super hot lots
    let prio: Vec<(u32, bool)> = p.iter().map(|p| (p.priority, p.super_hot)).collect();
    assert_eq!(prio, [(10, false), (20, false), (30, true)]);
    let release: Vec<ReleaseDist> = p.iter().map(|p| p.release_dist).collect();
    assert_eq!(release, [ReleaseDist::Constant, ReleaseDist::Exponential, ReleaseDist::Constant]);

    // PM: Etch_1 every 30 days for 12 h, first after 20 days; Litho_1 every 40 lots for 30 min
    let pm = &fab.equipment["Etch_1"].pm;
    assert_eq!(pm.len(), 1);
    assert_eq!((pm[0].every_h, pm[0].duration_h, pm[0].first_h), (Some(720.0), 12.0, Some(480.0)));
    assert_eq!(pm[0].duration_offset_h, 2.0); // uniform 12 +/- 2 h
    let pm = &fab.equipment["Litho_1"].pm;
    assert_eq!((pm[0].every_wafers, pm[0].every_h, pm[0].duration_h), (Some(1000), None, 0.5));
    assert!(fab.equipment["Diff_1"].pm.is_empty());

    // the cleanroom fits the bay grid
    assert!(fab.site.cleanroom_width_m >= 4.0 * 9.0);

    let notes = import.notes.join("\n");
    for want in [
        "4 tool groups, 57 tools, 1 routes, 3 lot types",
        "2 preventive maintenance plans",
        "2 steps need setups (1 before every job",
        "2 sequence-dependent setup times",
        "1 setup campaigns (MINMAL NUMBER OF RUNS as min_runs)",
        "setups no step needs: SU9",
        "setup matrix not read: Setup_Matrix_Litho_Gas",
        "1 tool groups with Setupavoidancerule use ls",
        "1 steps with rework (REWORK PROBABILITY, back to STEP FOR REWORK)",
        "2 critical queue times (STEP FOR CRITICAL QUEUE TIME, CQT; 1 given at their end step)",
        "not read (step not found, or rework not back, or 100 %): Route_A 2 rework to 9",
        "1 steps with LTL dedication (STEP FOR LTL DEDICATION as dedicated_to)",
        "lot priorities from PRIORITY (3 lot types) and 1 super hot lot types",
        "SMT2020's are 7.5 +/- 2.5 min (run --transport-min 7.5 --transport-offset 2.5",
        "1 steps with uniform process times (process_time_offset_min",
        "1 with uniform durations",
        "1 lot types released at exponential intervals",
        "1 sampled steps",
    ] {
        assert!(notes.contains(want), "missing {want:?} in notes:\n{notes}");
    }
}

#[test]
fn load_picks_the_reader_by_extension() {
    let mut registry = Registry::new();
    wafertwin_ingest::register(&mut registry);
    let fab = load(&mini(), None, &registry).unwrap();
    assert_eq!(fab.tool_groups.len(), 4);
    let err = smt2020::read(Path::new("no/such.xlsx")).unwrap_err().to_string();
    assert!(err.contains("such.xlsx"), "{err}");
}

/// `WAFERTWIN_SMT2020=path/to/SMT_2020_Model_Data_-_HVLM.xlsx` (or a folder).
#[test]
fn real_workbooks_convert_when_given() {
    let Some(path) = std::env::var_os("WAFERTWIN_SMT2020").map(PathBuf::from) else { return };
    let files: Vec<PathBuf> = if path.is_dir() {
        std::fs::read_dir(&path)
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("SMT_2020")))
            .collect()
    } else {
        vec![path]
    };
    assert!(!files.is_empty());
    for f in files {
        let import = smt2020::read(&f).unwrap_or_else(|e| panic!("{e}"));
        let fab = FabInputs::from_raw(&import.spec).unwrap_or_else(|e| panic!("{}: {e}", f.display()));
        println!("{}:\n  {}", f.display(), import.notes.join("\n  "));
        assert!(fab.tool_groups.len() > 100 && !fab.products.is_empty(), "{}", f.display());
    }
}

#[test]
fn engineering_lots_are_released_at_their_mean_interval() {
    // smt2020_mini_e.xlsx: the mini workbook plus 5 engineering lots 12 h apart
    // (4, 6, 5, 5, 5 wafers, each due 6 days after its start) and a lot type
    // with neither a release interval nor listed lots
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/smt2020_mini_e.xlsx");
    let import = smt2020::read(&path).unwrap();
    let fab = FabInputs::from_raw(&import.spec).unwrap();
    let ids: Vec<&str> = fab.products.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(ids, ["Regular_A", "Hot_A", "SuperHot_A", "Engineering_A"]);
    let eng = &fab.products[3];
    assert_eq!(eng.lot_size, 5);
    // a 5-wafer lot every 12 h
    assert!(close(eng.wafer_starts_per_month, 5.0 * MINUTES_PER_MONTH / 720.0), "{}", eng.wafer_starts_per_month);
    let regular = &fab.products[0];
    assert!(close(eng.due_flow_factor / regular.due_flow_factor, 6.0 / 10.0), "{}", eng.due_flow_factor);
    let notes = import.notes.join("\n");
    assert!(notes.contains("Engineering_A (5 lots over 2 days, 5.00 wafers a lot)"), "{notes}");
    assert!(notes.contains("not released: Ghost_A"), "{notes}");
    // its LTL dedication is given at step 3, pointing forward: the same as 4 -> 3
    let ltl: Vec<Option<&str>> = fab.routes["Route_A"].steps.iter().map(|s| s.dedicated_to.as_deref()).collect();
    assert_eq!(ltl, [None, None, None, Some("Route_A-003"), None]);
    assert!(!notes.contains("LTL dedication to"), "{notes}");
}
