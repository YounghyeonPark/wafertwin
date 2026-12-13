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

/// A line of steps `(group, minutes)`, one tool a group, fed one lot every
/// 20 minutes, 3 days.
fn line(steps: &[(&str, f64)], control: Option<ReleaseControl>) -> Result<Vec<SimEvent>, wafertwin_sim::SimError> {
    let products: Vec<ProductSpec> = vec![
        from_value(json!({"id": "P", "name": "P", "route_id": "R", "wafer_starts_per_month": 25.0 * MONTH_MIN / 20.0}))
            .unwrap(),
    ];
    let route: Vec<_> = steps
        .iter()
        .enumerate()
        .map(|(k, (g, m))| json!({"id": format!("s{k}"), "name": "s", "tool_group": g, "process_time_min": m}))
        .collect();
    let routes: BTreeMap<String, Route> =
        [("R".to_string(), from_value(json!({"id": "R", "steps": route})).unwrap())].into();
    let (mut groups, mut bays, mut placements) = (Vec::new(), Vec::new(), Vec::new());
    for (k, (g, _)) in steps.iter().enumerate() {
        groups.push(from_value(json!({"id": g, "equipment_type": g, "count": 1})).unwrap());
        bays.push({
            let mut v = Bay::default();
            v.id = g.to_string();
            v.x_m = 20.0 * k as f64;
            v.y_m = 0.0;
            v.width_m = 10.0;
            v.length_m = 20.0;
            v.faces = Default::default();
            v
        });
        placements.push({
            let mut v = Placement::default();
            v.tool_id = format!("{g}-01");
            v.tool_group = g.to_string();
            v.bay = g.to_string();
            v.x_m = 0.0;
            v.y_m = 0.0;
            v.rotation_deg = 0.0;
            v
        });
    }
    let layout = {
        let mut v = Layout::default();
        v.id = "l".into();
        v.site_id = "s".into();
        v.bays = bays;
        v.placements = placements;
        v.issues = vec![];
        v
    };
    let scenario = {
        let mut v = Scenario::new("release");
        v.horizon_h = 72.0;
        v.failures = false;
        v.transport_min = Some(1.0);
        v.release_control = control;
        v
    };
    let mut registry = Registry::new();
    wafertwin_sim::register(&mut registry);
    let (equipment, recipes) = (BTreeMap::new(), BTreeMap::new());
    let input = {
        let mut v = SimInput::new(&products, &routes, &groups, &layout, &scenario, &equipment);
        v.recipes = &recipes;
        v
    };
    run(input, &registry)
}

/// One tool running 30-minute lots.
fn simulate(control: Option<ReleaseControl>) -> Vec<SimEvent> {
    line(&[("A", 30.0)], control).unwrap()
}

fn conwip(n: u32) -> Option<ReleaseControl> {
    Some({
        let mut v = ReleaseControl::default();
        v.wip_lots = Some(n);
        v
    })
}

/// A 10-minute step feeding a 30-minute bottleneck.
const TWO: [(&str, f64); 2] = [("A", 10.0), ("B", 30.0)];

fn workload(h: f64, bottleneck: Option<&str>) -> Option<ReleaseControl> {
    Some({
        let mut v = ReleaseControl::default();
        v.bottleneck_h = Some(h);
        v.bottleneck = bottleneck.map(String::from);
        v
    })
}

/// Most lots at once released but not yet tracked in at a tool of `group`.
fn most_ahead_of(events: &[SimEvent], group: &str) -> i64 {
    let (mut n, mut most) = (0, 0);
    for e in events {
        match e.kind {
            EventKind::LotRelease => n += 1,
            EventKind::TrackIn if e.tool_id.as_deref().is_some_and(|t| t.starts_with(group)) => n -= 1,
            _ => {}
        }
        most = most.max(n);
    }
    most
}

fn mean_ct(events: &[SimEvent]) -> f64 {
    let release: BTreeMap<&str, f64> =
        of(events, EventKind::LotRelease).iter().map(|e| (e.lot_id.as_deref().unwrap(), e.t)).collect();
    let ships = of(events, EventKind::LotShip);
    ships.iter().map(|e| e.t - release[e.lot_id.as_deref().unwrap()]).sum::<f64>() / ships.len() as f64
}

fn of(events: &[SimEvent], kind: EventKind) -> Vec<&SimEvent> {
    events.iter().filter(|e| e.kind == kind).collect()
}

#[test]
fn the_line_never_holds_more_lots_than_the_cap() {
    let events = simulate(conwip(3));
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
    let events = simulate(conwip(3));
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
    let capped = simulate(conwip(1000));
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
fn workload_release_keeps_the_bottleneck_busy_with_little_ahead_of_it() {
    let free = line(&TWO, None).unwrap();
    // B is found as the bottleneck: 1 hour = 2 lots of B's work; one is
    // released only while less than that waits, so at most 2 are ahead of it
    let held = line(&TWO, workload(1.0, None)).unwrap();
    assert!(most_ahead_of(&free, "B-") > 50, "{}", most_ahead_of(&free, "B-"));
    assert_eq!(most_ahead_of(&held, "B-"), 2);
    let shipped = |e: &[SimEvent]| of(e, EventKind::LotShip).len();
    assert!(shipped(&held) + 1 >= shipped(&free), "{} vs {}", shipped(&held), shipped(&free));
    assert!(mean_ct(&held) < 0.15 * mean_ct(&free), "{} vs {}", mean_ct(&held), mean_ct(&free));
    // held lots go in at B's track-ins, oldest first
    let ids: Vec<&str> = of(&held, EventKind::LotRelease).iter().map(|e| e.lot_id.as_deref().unwrap()).collect();
    assert!(ids.windows(2).all(|w| w[0] < w[1]));
}

#[test]
fn workload_release_counts_only_the_named_group() {
    // A as the "bottleneck": a lot counts until it starts at A, so B's queue grows
    let held = line(&TWO, workload(1.0, Some("A"))).unwrap();
    assert!(most_ahead_of(&held, "A-") <= 7);
    assert!(most_ahead_of(&held, "B-") > 50);
    let err = line(&TWO, workload(1.0, Some("C"))).unwrap_err();
    assert_eq!(err.to_string(), "release control bottleneck \"C\" is not a planned tool group");
}

#[test]
fn both_limits_hold_together() {
    let held = line(
        &TWO,
        Some({
            let mut v = ReleaseControl::default();
            v.wip_lots = Some(1);
            v.bottleneck_h = Some(10.0);
            v.bottleneck = None;
            v
        }),
    )
    .unwrap();
    let mut wip = 0;
    for e in &held {
        wip += match e.kind {
            EventKind::LotRelease => 1,
            EventKind::LotShip => -1,
            _ => 0,
        };
        assert!(wip <= 1);
    }
}

#[test]
fn a_release_control_needs_a_valid_limit() {
    let ok = |rc: serde_json::Value| from_value::<Scenario>(json!({"id": "x", "release_control": rc})).is_ok();
    assert!(!ok(json!({"wip_lots": 0})));
    assert!(ok(json!({"wip_lots": 1})));
    assert!(!ok(json!({})));
    assert!(!ok(json!({"bottleneck_h": 0.0})));
    assert!(ok(json!({"bottleneck_h": 0.5, "bottleneck": "B"})));
    assert!(!ok(json!({"wip_lots": 3, "bottleneck": "B"})));
}
