//! `Options.stream`: the same outputs as holding all events in memory.

use std::path::{Path, PathBuf};

use wafertwin_cli::{Format, Options, run_example};

fn spec() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/minifab/fabspec.json")
}

fn files(dir: &Path) -> Vec<(String, Vec<u8>)> {
    let mut out: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| {
            let e = e.unwrap();
            (e.file_name().to_string_lossy().into_owned(), std::fs::read(e.path()).unwrap())
        })
        .collect();
    out.sort();
    out
}

#[test]
fn a_streamed_run_writes_the_same_files() {
    for scene_hours in [Some(12.0), None] {
        let dir = tempfile::tempdir().unwrap();
        // 60 days: more events than one streamed batch
        let opts = {
            let mut v = Options::default();
            v.horizon_h = 24.0 * 60.0;
            v.format = Format::Parquet;
            v.scene_hours = scene_hours;
            v.vehicles = Some(2);
            v
        };
        let held = run_example(&spec(), &dir.path().join("held"), &opts).unwrap();
        let streamed = run_example(&spec(), &dir.path().join("streamed"), &{
            let mut v = opts;
            v.stream = true;
            v
        })
        .unwrap();
        assert!(held.alarms > 0);
        assert_eq!(held.alarms, streamed.alarms);
        assert_eq!(held.readings, streamed.readings);
        let (a, b) = (files(&dir.path().join("held")), files(&dir.path().join("streamed")));
        assert_eq!(a.iter().map(|f| &f.0).collect::<Vec<_>>(), b.iter().map(|f| &f.0).collect::<Vec<_>>());
        for (x, y) in a.iter().zip(&b) {
            assert!(x.1 == y.1, "{} differs", x.0);
        }
        let n = wafertwin_parquet::read_events(&dir.path().join("streamed/events.parquet")).unwrap().len();
        assert!(n > wafertwin_sim::STREAM_CHUNK, "{n} events");
    }
}

#[test]
fn streaming_needs_parquet() {
    let dir = tempfile::tempdir().unwrap();
    let opts = {
        let mut v = Options::default();
        v.horizon_h = 24.0;
        v.stream = true;
        v
    };
    let err = run_example(&spec(), dir.path(), &opts).unwrap_err();
    assert!(err.to_string().contains("Parquet"), "{err}");
}

#[test]
fn alarms_apart_hold_the_same_events_without_a_second_pass() {
    let dir = tempfile::tempdir().unwrap();
    let opts = {
        let mut v = Options::default();
        v.horizon_h = 24.0 * 60.0;
        v.format = Format::Parquet;
        v.scene_hours = Some(12.0);
        v.vehicles = Some(2);
        v
    };
    let held = run_example(&spec(), &dir.path().join("held"), &opts).unwrap();
    for stream in [false, true] {
        let name = format!("apart-{stream}");
        let apart = {
            let mut v = opts.clone();
            v.stream = stream;
            v.alarms_apart = true;
            v
        };
        let run = run_example(&spec(), &dir.path().join(&name), &apart).unwrap();
        assert_eq!(held.alarms, run.alarms);
        let read = |d: &str, f: &str| wafertwin_parquet::read_events(&dir.path().join(d).join(f)).unwrap();
        let alarms = read(&name, "alarms.parquet");
        assert_eq!(alarms.len(), held.alarms);
        assert!(alarms.iter().all(|a| a.kind == wafertwin_core::EventKind::Alarm));
        let merged = wafertwin_cli::merge_alarms(read(&name, "events.parquet"), alarms);
        assert!(merged == read("held", "events.parquet"), "stream {stream}: merged events differ");
        // every other file is the same
        let (a, b) = (files(&dir.path().join("held")), files(&dir.path().join(&name)));
        let other = |f: &&(String, Vec<u8>)| !f.0.starts_with("events.") && !f.0.starts_with("alarms.");
        let (a, b): (Vec<_>, Vec<_>) = (a.iter().filter(other).collect(), b.iter().filter(other).collect());
        assert_eq!(a.iter().map(|f| &f.0).collect::<Vec<_>>(), b.iter().map(|f| &f.0).collect::<Vec<_>>());
        for (x, y) in a.iter().zip(&b) {
            assert!(x.1 == y.1, "stream {stream}: {} differs", x.0);
        }
    }
}
