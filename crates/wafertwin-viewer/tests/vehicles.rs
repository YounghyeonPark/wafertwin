//! Vehicle runs in scene.json (vehicle contention).

use std::collections::BTreeMap;

use wafertwin_core::plugins::ExportContext;
use wafertwin_core::{Bay, EventKind, Layout, SimEvent};
use wafertwin_viewer::{scene, scene_json};

fn ev(t: f64, kind: EventKind, lot: &str, at: &str, vehicle: Option<&str>, value: Option<f64>) -> SimEvent {
    let mut e = SimEvent::new(t, kind);
    e.lot_id = Some(lot.into());
    e.location = Some(at.into());
    e.vehicle_id = vehicle.map(Into::into);
    e.value = value;
    e
}

#[test]
fn vehicle_runs_join_up() {
    let bay = |id: &str, x: f64| {
        let mut v = Bay::default();
        v.id = id.into();
        v.x_m = x;
        v.y_m = 0.0;
        v.width_m = 10.0;
        v.length_m = 20.0;
        v.faces = Default::default();
        v
    };
    let layout = {
        let mut v = Layout::default();
        v.id = "l".into();
        v.site_id = "s".into();
        v.bays = vec![bay("A", 0.0), bay("B", 100.0)];
        v.placements = vec![];
        v.issues = vec![];
        v
    };
    let equipment = BTreeMap::new();
    let ctx = {
        let mut v = ExportContext::default();
        v.equipment = &equipment;
        v
    };
    let v = Some("V001");
    let events = vec![
        // from the line's start to A (drawn at A), then 2 min empty from A to B and loaded back
        ev(0.0, EventKind::MoveStart, "L1", "__start__", v, Some(0.0)),
        ev(1.0, EventKind::MoveEnd, "L1", "A", v, None),
        ev(10.0, EventKind::MoveRequest, "L2", "B", None, None),
        ev(12.0, EventKind::MoveStart, "L2", "B", v, Some(2.0)),
        ev(15.0, EventKind::MoveEnd, "L2", "A", v, None),
    ];
    let s = scene(&layout, &events, &ctx);
    assert_eq!(
        s.vehicles["V001"],
        vec![
            [0.0, 1.0, 5.0, 0.0, 5.0, 0.0, 1.0],
            [10.0, 12.0, 5.0, 0.0, 105.0, 0.0, 0.0],
            [12.0, 15.0, 105.0, 0.0, 5.0, 0.0, 1.0],
        ]
    );
    assert_eq!(s.moves.len(), 1, "lot moves need a bay at both ends");
    // without vehicles the key is left out
    let plain: Vec<SimEvent> = events.iter().filter(|e| e.vehicle_id.is_none()).cloned().collect();
    assert!(!scene_json(&layout, &plain, &ctx).contains("vehicles"));
    assert!(scene_json(&layout, &events, &ctx).contains(r#""vehicles":{"V001":[[0.0,1.0,"#));
}
