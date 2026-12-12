//! Events and readings survive a Parquet round trip unchanged.

use std::path::PathBuf;

use wafertwin_core::{EventKind, SensorFaultKind, SimEvent, read_jsonl};
use wafertwin_parquet::{Error, EventWriter, ReadingWriter, read_events, read_readings, write_events};
use wafertwin_sensors::Reading;

fn sample() -> Vec<SimEvent> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../wafertwin-core/tests/fixtures/events_sample.jsonl");
    read_jsonl(&path).unwrap().collect::<Result<_, _>>().unwrap()
}

#[test]
fn every_event_kind_round_trips_across_row_groups() {
    let events = sample();
    assert_eq!(events.iter().map(|e| e.kind).collect::<std::collections::BTreeSet<_>>().len(), EventKind::ALL.len());
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("sub/events.parquet");
    // three passes over the sample in row groups of 7 rows
    let all: Vec<SimEvent> = events.iter().chain(&events).chain(&events).cloned().collect();
    let mut w = EventWriter::with_row_groups(&path, 7).unwrap();
    for e in &all {
        w.push(e).unwrap();
    }
    assert_eq!(w.finish().unwrap(), all.len());
    assert_eq!(read_events(&path).unwrap(), all);

    let one = dir.path().join("one.parquet");
    assert_eq!(write_events(&one, &events).unwrap(), events.len());
    assert_eq!(read_events(&one).unwrap(), events);
}

#[test]
fn readings_round_trip_and_files_are_checked() {
    let rows = [
        Reading {
            t: 0.0,
            tool_id: "ETCH-01",
            sensor_id: "rf_forward",
            value: 1499.25,
            state: "PROD",
            recipe_id: Some("ETCH-POLY"),
            phase: Some("main_etch"),
            target: 1500.0,
            minutes_to_failure: Some(123.5),
            sensor_fault: Some(SensorFaultKind::Stuck),
        },
        Reading {
            t: 5.0,
            tool_id: "ETCH-01",
            sensor_id: "rf_forward",
            value: 0.125,
            state: "IDLE",
            recipe_id: None,
            phase: None,
            target: 0.0,
            minutes_to_failure: None,
            sensor_fault: None,
        },
    ];
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("sensors.parquet");
    let mut w = ReadingWriter::with_row_groups(&path, 1).unwrap();
    for r in &rows {
        w.push(r).unwrap();
    }
    assert_eq!(w.finish().unwrap(), 2);
    let back = read_readings(&path).unwrap();
    assert_eq!(back, rows.iter().map(Reading::to_reading).collect::<Vec<_>>());

    // a readings file is not an events file
    assert!(matches!(read_events(&path), Err(Error::Format(_))));
    assert!(matches!(read_events(&dir.path().join("missing.parquet")), Err(Error::Core(_))));
}

#[test]
fn an_empty_file_has_no_rows() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("empty.parquet");
    assert_eq!(write_events(&path, &[]).unwrap(), 0);
    assert!(read_events(&path).unwrap().is_empty());
}
