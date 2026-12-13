//! `replay` re-plays a log as live events (tests of the Python reference's behaviour).

use serde_json::json;
use wafertwin_connect::{ReplaySource, register};
use wafertwin_core::plugins::{LiveSource, PluginError};
use wafertwin_core::{EventKind, Registry, SimEvent, Source, write_jsonl};

fn log() -> (tempfile::TempDir, std::path::PathBuf, Vec<SimEvent>) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("events.jsonl");
    let mut a = SimEvent::new(0.0, EventKind::LotRelease);
    a.lot_id = Some("L1".into());
    let mut b = SimEvent::new(2.5, EventKind::ToolState);
    b.tool_id = Some("ETCH-01".into());
    b.state = Some("PROD".into());
    let events = vec![a, b];
    write_jsonl(&events, &path).unwrap();
    (dir, path, events)
}

#[test]
fn replays_events_as_live() {
    let (_dir, path, events) = log();
    let got: Vec<SimEvent> = ReplaySource::new(&path).stream().unwrap().map(Result::unwrap).collect();
    assert_eq!(got.len(), events.len());
    for (g, e) in got.iter().zip(&events) {
        assert_eq!(g.source, Source::Live);
        assert_eq!(
            {
                let mut v = g.clone();
                v.source = Source::Sim;
                v
            },
            *e
        );
    }
}

#[test]
fn registered_with_config() {
    let (_dir, path, _) = log();
    let mut reg = Registry::new();
    register(&mut reg);
    let p = path.to_str().unwrap();
    for config in [json!(p), json!({ "path": p })] {
        let source = reg.live_sources.get_with(ReplaySource::NAME, &config).unwrap();
        assert_eq!(source.stream().unwrap().count(), 2);
    }
    let no_path = reg.live_sources.get(ReplaySource::NAME).unwrap();
    assert!(no_path.stream().is_err());
    let bad = reg.live_sources.get_with(ReplaySource::NAME, &json!({ "path": 3 }));
    assert!(matches!(bad, Err(PluginError::Config { .. })));
}

#[test]
fn a_broken_line_is_an_error_with_its_line_number() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("bad.jsonl");
    std::fs::write(&path, "{\"t\":1,\"kind\":\"queue\"}\n{\"t\":2,\"kind\":\"nope\"}\n").unwrap();
    let results: Vec<_> = ReplaySource::new(&path).stream().unwrap().collect();
    assert!(results[0].is_ok());
    assert!(results[1].as_ref().unwrap_err().to_string().contains(":2"), "{:?}", results[1]);
}
