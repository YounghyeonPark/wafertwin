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
        let opts = Options {
            horizon_h: 24.0 * 60.0,
            format: Format::Parquet,
            scene_hours,
            vehicles: Some(2),
            ..Options::default()
        };
        let held = run_example(&spec(), &dir.path().join("held"), &opts).unwrap();
        let streamed = run_example(&spec(), &dir.path().join("streamed"), &Options { stream: true, ..opts }).unwrap();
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
    let opts = Options { horizon_h: 24.0, stream: true, ..Options::default() };
    let err = run_example(&spec(), dir.path(), &opts).unwrap_err();
    assert!(err.to_string().contains("Parquet"), "{err}");
}
