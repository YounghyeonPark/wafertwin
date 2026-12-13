//! CONWIP release control (`Scenario.release_control`): a release waits
//! while `wip_lots` lots are in the line and goes in when one ships, the
//! oldest order first; the `lot_release` value is the wait.

use std::collections::BTreeMap;

use serde_json::json;
use wafertwin_core::{
    Bay, EventKind, Layout, Placement, ProductSpec, Registry, ReleaseControl, Route, Scenario, SimEvent, from_value,
};
use wafertwin_sim::{SimInput, run};

const MONTH_MIN: f64 = 30.0 * 24.0 * 60.0;

/// One tool running 30-minute lots, fed one lot every 20 minutes, 3 days.
fn simulate(control: Option<ReleaseControl>) -> Vec<SimEvent> {
    let products: Vec<ProductSpec> = vec![
        from_value(json!({"id": "P", "name": "P", "route_id": "R", "wafer_starts_per_month": 25.0 * MONTH_MIN / 20.0}))
            .unwrap(),
    ];
    let routes: BTreeMap<String, Route> = [(
        "R".to_string(),
        from_value(
            json!({"id": "R", "steps": [{"id": "s0", "name": "s", "tool_group": "A", "process_time_min": 30.0}]}),
        )
        .unwrap(),
    )]
    .into();
    let groups = vec![from_value(json!({"id": "A", "equipment_type": "A", "count": 1})).unwrap()];
    let layout = Layout {
        id: "l".into(),
        site_id: "s".into(),
        bays: vec![Bay {
            id: "A".into(),
            x_m: 0.0,
            y_m: 0.0,
            width_m: 10.0,
            length_m: 20.0,
            faces: Default::default(),
        }],
        placements: vec![Placement {
            tool_id: "A-01".into(),
            tool_group: "A".into(),
            bay: "A".into(),
            x_m: 0.0,
            y_m: 0.0,
            rotation_deg: 0.0,
        }],
        issues: vec![],
    };
    let scenario = Scenario {
        horizon_h: 72.0,
        failures: false,
        transport_min: Some(1.0),
        release_control: control,
        ..Scenario::new("release")
    };
    let mut registry = Registry::new();
    wafertwin_sim::register(&mut registry);
    let (equipment, recipes) = (BTreeMap::new(), BTreeMap::new());
    let input = SimInput {
        products: &products,
        routes: &routes,
        tool_groups: &groups,
        layout: &layout,
        scenario: &scenario,
        amhs: None,
        equipment: &equipment,
        recipes: &recipes,
    };
    run(input, &registry).unwrap()
}

fn of(events: &[SimEvent], kind: EventKind) -> Vec<&SimEvent> {
    events.iter().filter(|e| e.kind == kind).collect()
}

#[test]
fn the_line_never_holds_more_lots_than_the_cap() {
    let events = simulate(Some(ReleaseControl { wip_lots: 3 }));
    let mut wip: i64 = 0;
    let mut most = 0;
    for e in &events {
        match e.kind {
            EventKind::LotRelease => wip += 1,
            EventKind::LotShip => wip -= 1,
            _ => {}
        }
        most = most.max(wip);
    }
    assert_eq!(most, 3);
    // the tool is the limit (one lot per 30 min), so releases wait
    let releases = of(&events, EventKind::LotRelease);
    assert!(releases.iter().filter(|e| e.value.unwrap() > 0.0).count() > 100);
}

#[test]
fn orders_go_in_first_planned_first_released_when_a_lot_ships() {
    let events = simulate(Some(ReleaseControl { wip_lots: 3 }));
    let releases = of(&events, EventKind::LotRelease);
    let ids: Vec<&str> = releases.iter().map(|e| e.lot_id.as_deref().unwrap()).collect();
    let mut sorted = ids.clone();
    sorted.sort();
    assert_eq!(ids, sorted);
    // the planned release times are those of the uncontrolled run
    let free = simulate(None);
    let planned: BTreeMap<&str, f64> =
        of(&free, EventKind::LotRelease).iter().map(|e| (e.lot_id.as_deref().unwrap(), e.t)).collect();
    let ships: Vec<f64> = of(&events, EventKind::LotShip).iter().map(|e| e.t).collect();
    for e in &releases {
        let id = e.lot_id.as_deref().unwrap();
        let hold = e.value.unwrap();
        assert!((e.t - hold - planned[id]).abs() < 1e-6, "{id}: {} - {hold} vs {}", e.t, planned[id]);
        // a held lot goes in at a ship
        if hold > 0.0 {
            assert!(ships.contains(&e.t), "{id} at {}", e.t);
        }
    }
}

#[test]
fn a_cap_that_never_binds_changes_only_the_release_values() {
    let free = simulate(None);
    let capped = simulate(Some(ReleaseControl { wip_lots: 1000 }));
    assert_eq!(free.len(), capped.len());
    for (a, b) in free.iter().zip(&capped) {
        if a.kind == EventKind::LotRelease {
            assert_eq!(a.value, None);
            assert_eq!(b.value, Some(0.0));
            assert_eq!((a.t, &a.lot_id), (b.t, &b.lot_id));
        } else {
            assert_eq!(a, b);
        }
    }
}

#[test]
fn a_cap_of_zero_lots_is_rejected() {
    let scenario = json!({"id": "x", "release_control": {"wip_lots": 0}});
    assert!(from_value::<Scenario>(scenario).is_err());
    let scenario = json!({"id": "x", "release_control": {"wip_lots": 1}});
    assert!(from_value::<Scenario>(scenario).is_ok());
}
