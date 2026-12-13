//! Lot priorities and super hot lots.

use std::collections::BTreeMap;

use serde_json::{Value, json};
use wafertwin_core::{EquipmentType, EventKind, Layout, ProductSpec, Registry, Route, Scenario, SimEvent, from_value};
use wafertwin_sim::{SimInput, product_of_lot, run};

const MONTH_MIN: f64 = 30.0 * 24.0 * 60.0;

/// A product of 25-wafer lots released every `every_min` on `route`, with extra fields.
fn product(id: &str, route: &str, every_min: f64, extra: Value) -> Value {
    let mut p =
        json!({"id": id, "name": id, "route_id": route, "wafer_starts_per_month": 25.0 * MONTH_MIN / every_min});
    p.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
    p
}

/// Runs 20 days without failures; every tool group has one tool and the rule `dispatch`.
fn simulate(products: &[Value], routes: &[Value], transport_min: f64, dispatch: &str) -> Vec<SimEvent> {
    simulate_with(products, routes, transport_min, dispatch, false)
}

/// [`simulate`], with super hot lots reserving ahead or not.
fn simulate_with(
    products: &[Value],
    routes: &[Value],
    transport_min: f64,
    dispatch: &str,
    reserve_ahead: bool,
) -> Vec<SimEvent> {
    let products: Vec<ProductSpec> = products.iter().map(|p| from_value(p.clone()).unwrap()).collect();
    let routes: BTreeMap<String, Route> =
        routes.iter().map(|r| from_value::<Route>(r.clone()).unwrap()).map(|r| (r.id.clone(), r)).collect();
    let mut ids: Vec<String> = routes.values().flat_map(|r| r.steps.iter().map(|s| s.tool_group.clone())).collect();
    ids.sort();
    ids.dedup();
    let equipment: BTreeMap<String, EquipmentType> = ids
        .iter()
        .map(|g| (g.clone(), from_value(json!({"id": g, "name": g, "footprint_m": [2.0, 3.0]})).unwrap()))
        .collect();
    let groups: Vec<_> = ids
        .iter()
        .map(|g| from_value(json!({"id": g, "equipment_type": g, "count": 1, "dispatch_rule": dispatch})).unwrap())
        .collect();
    let layout = Layout { id: "l".into(), site_id: "s".into(), bays: vec![], placements: vec![], issues: vec![] };
    let scenario = Scenario {
        horizon_h: 24.0 * 20.0,
        failures: false,
        transport_min: Some(transport_min),
        reserve_ahead,
        ..Scenario::new("p")
    };
    let mut registry = Registry::new();
    wafertwin_sim::dispatch::register(&mut registry);
    let input = SimInput {
        products: &products,
        routes: &routes,
        tool_groups: &groups,
        layout: &layout,
        scenario: &scenario,
        amhs: None,
        equipment: &equipment,
        recipes: &BTreeMap::new(),
    };
    run(input, &registry).unwrap()
}

/// Mean release-to-ship minutes of each product's shipped lots.
fn cycle_times(events: &[SimEvent]) -> BTreeMap<String, f64> {
    let mut release = BTreeMap::new();
    let mut sums: BTreeMap<String, (f64, f64)> = BTreeMap::new();
    for e in events {
        let Some(lot) = e.lot_id.as_deref() else { continue };
        match e.kind {
            EventKind::LotRelease => {
                release.insert(lot.to_string(), e.t);
            }
            EventKind::LotShip => {
                let s = sums.entry(product_of_lot(lot).unwrap().to_string()).or_default();
                s.0 += e.t - release[lot];
                s.1 += 1.0;
            }
            _ => {}
        }
    }
    sums.into_iter().map(|(p, (sum, n))| (p, sum / n)).collect()
}

/// For each of `product`'s lots at `step` on `tool`: whether the tool was idle
/// when the lot set off there (`moved`) or when it joined the queue, and how
/// long it waited in the queue.
fn waits(events: &[SimEvent], product: &str, step: &str, tool: &str, moved: bool) -> Vec<(bool, f64)> {
    let mut idle = true;
    let mut pending: BTreeMap<&str, bool> = BTreeMap::new(); // lot -> tool idle when it set off
    let mut queued: BTreeMap<&str, (bool, f64)> = BTreeMap::new();
    let mut out = Vec::new();
    for e in events {
        if e.kind == EventKind::ToolState && e.tool_id.as_deref() == Some(tool) {
            idle = e.state.as_deref() == Some("IDLE");
        }
        let Some(lot) = e.lot_id.as_deref() else { continue };
        if product_of_lot(lot) != Some(product) {
            continue;
        }
        match e.kind {
            EventKind::MoveStart => {
                pending.insert(lot, idle);
            }
            EventKind::Queue if e.step_id.as_deref() == Some(step) => {
                let was_idle = if moved { pending[lot] } else { idle };
                queued.insert(lot, (was_idle, e.t));
            }
            EventKind::TrackIn if e.step_id.as_deref() == Some(step) => {
                let (was_idle, t) = queued[lot];
                out.push((was_idle, e.t - t));
            }
            _ => {}
        }
    }
    out
}

/// One overloaded tool M (25 min per lot, regular lots R every 24 min, so a
/// queue builds up) and special lots S every 6 h.
fn busy_tool(special: Value, rule: &str) -> Vec<SimEvent> {
    let route = json!({"id": "A", "steps": [{"id": "A-1", "name": "m", "tool_group": "M", "process_time_min": 25.0}]});
    simulate(&[product("R", "A", 24.0, json!({})), product("S", "A", 360.0, special)], &[route], 2.0, rule)
}

#[test]
fn equal_priorities_change_nothing() {
    let plain = busy_tool(json!({}), "fifo");
    assert_eq!(busy_tool(json!({"priority": 0, "super_hot": false}), "fifo"), plain);
    assert_ne!(busy_tool(json!({"priority": 1}), "fifo"), plain);
}

#[test]
fn higher_priority_lots_go_first_whatever_the_rule() {
    for rule in wafertwin_sim::dispatch::BUILT_IN {
        let plain = cycle_times(&busy_tool(json!({}), rule));
        let events = busy_tool(json!({"priority": 10}), rule);
        let hot = cycle_times(&events);
        // (under LIFO S, often the latest arrival, runs early anyway, and the
        // lots that ship are the recent ones, so cycle times say little)
        if rule != "lifo" {
            assert!(hot["S"] < 0.5 * plain["S"], "{rule}: hot {} vs {}", hot["S"], plain["S"]);
            assert!(hot["S"] < hot["R"], "{rule}: {hot:?}");
        }
        // a hot lot waits at most for the job running when it arrives
        let w = waits(&events, "S", "A-1", "M-01", false);
        assert!(w.iter().all(|&(_, w)| w <= 25.0), "{rule}: {w:?}");
    }
}

#[test]
fn super_hot_lots_never_wait_for_a_batch() {
    // B batches up to 4 lots for 60 min and waits up to 60 min for a fuller batch
    let route = json!({"id": "A", "steps": [
        {"id": "A-1", "name": "b", "tool_group": "B", "process_time_min": 60.0, "batch_size_lots": 4}]});
    let run = |special| {
        let products = [product("R", "A", 40.0, json!({})), product("S", "A", 360.0, special)];
        waits(&simulate(&products, std::slice::from_ref(&route), 2.0, "fifo"), "S", "A-1", "B-01", false)
    };
    // a hot lot heads the queue but still waits for the batch to fill
    let hot = run(json!({"priority": 10}));
    assert!(hot.iter().any(|&(idle, w)| idle && w > 0.0), "{hot:?}");
    // a super hot lot that finds the tool idle starts at once
    let super_hot = run(json!({"super_hot": true}));
    assert!(super_hot.iter().all(|&(idle, w)| !idle || w == 0.0), "{super_hot:?}");
    assert!(super_hot.iter().any(|&(idle, _)| idle));
}

#[test]
fn the_next_tool_is_held_for_a_super_hot_lot_in_transit() {
    // R runs on M only; S runs on P (5 min), then M. Moves take 10 min, so a
    // regular lot can reach M while an S lot is on its way there.
    let routes = [
        json!({"id": "A", "steps": [{"id": "A-1", "name": "m", "tool_group": "M", "process_time_min": 25.0}]}),
        json!({"id": "B", "steps": [
            {"id": "B-1", "name": "p", "tool_group": "P", "process_time_min": 5.0},
            {"id": "B-2", "name": "m", "tool_group": "M", "process_time_min": 25.0}]}),
    ];
    let run = |special| {
        let products = [product("R", "A", 33.0, json!({})), product("S", "B", 120.0, special)];
        waits(&simulate(&products, &routes, 10.0, "fifo"), "S", "B-2", "M-01", true)
    };
    // with priority alone, a regular lot sometimes takes the idle tool first
    let hot = run(json!({"priority": 10}));
    assert!(hot.iter().any(|&(idle, w)| idle && w > 0.0), "{hot:?}");
    // a super hot lot that set off towards an idle M finds it waiting
    let super_hot = run(json!({"super_hot": true}));
    assert!(super_hot.iter().all(|&(idle, w)| !idle || w == 0.0), "{super_hot:?}");
    assert!(super_hot.iter().filter(|&&(idle, _)| idle).count() > 10);
}

#[test]
fn super_hot_outranks_any_priority() {
    // S super hot with priority 0 against regular lots of priority 50
    let route = json!({"id": "A", "steps": [{"id": "A-1", "name": "m", "tool_group": "M", "process_time_min": 25.0}]});
    let products =
        [product("R", "A", 24.0, json!({"priority": 50})), product("S", "A", 360.0, json!({"super_hot": true}))];
    let events = simulate(&products, &[route], 2.0, "fifo");
    let ct = cycle_times(&events);
    assert!(ct["S"] < ct["R"], "{ct:?}");
    assert!(waits(&events, "S", "A-1", "M-01", false).iter().all(|&(_, w)| w <= 25.0));
}

/// R runs on M only (25 min, a lot every `every_r` min); S runs on P for an
/// hour, then on M (`m_step` extra fields), a super hot lot every 247 min.
fn ahead(reserve_ahead: bool, every_r: f64, m_step: Value) -> Vec<SimEvent> {
    let mut m = json!({"id": "B-2", "name": "m", "tool_group": "M", "process_time_min": 25.0});
    m.as_object_mut().unwrap().extend(m_step.as_object().unwrap().clone());
    let routes = [
        json!({"id": "A", "steps": [{"id": "A-1", "name": "m", "tool_group": "M", "process_time_min": 25.0}]}),
        json!({"id": "B", "steps": [{"id": "B-1", "name": "p", "tool_group": "P", "process_time_min": 60.0}, m]}),
    ];
    let products = [product("R", "A", every_r, json!({})), product("S", "B", 247.0, json!({"super_hot": true}))];
    simulate_with(&products, &routes, 10.0, "fifo", reserve_ahead)
}

#[test]
fn reserving_ahead_has_the_next_tool_ready_when_the_lot_arrives() {
    // M is ~90 % busy with R lots: a super hot lot coming from P mostly finds it running one
    let waits_at_m = |reserve| waits(&ahead(reserve, 30.0, json!({})), "S", "B-2", "M-01", true);
    let late = waits_at_m(false);
    assert!(late.iter().filter(|w| w.1 > 0.0).count() > late.len() / 2, "{late:?}");
    // held from its track-in at P, M is free when it gets there
    let ready = waits_at_m(true);
    assert!(ready.len() > 100 && ready.iter().all(|w| w.1 == 0.0), "{ready:?}");
    // the regular lots pay for the idle hour
    let (before, after) = (cycle_times(&ahead(false, 30.0, json!({}))), cycle_times(&ahead(true, 30.0, json!({}))));
    assert!(after["S"] < before["S"] && after["R"] > before["R"], "{before:?} {after:?}");
}

#[test]
fn a_reservation_for_a_skipped_step_is_given_back() {
    // half the S lots skip M: their hold on M must end, or R stops there
    let events = ahead(true, 40.0, json!({"sampling_probability": 0.5}));
    let shipped = |p: &str| {
        events
            .iter()
            .filter(|e| e.kind == EventKind::LotShip && product_of_lot(e.lot_id.as_deref().unwrap()) == Some(p))
            .count()
    };
    let released = events
        .iter()
        .filter(|e| e.kind == EventKind::LotRelease && product_of_lot(e.lot_id.as_deref().unwrap()) == Some("R"))
        .count();
    assert!(shipped("R") + 2 >= released, "{} of {released}", shipped("R"));
    // and the S lots that ran M did not wait there
    assert!(waits(&events, "S", "B-2", "M-01", true).iter().all(|w| w.1 == 0.0));
    assert!(shipped("S") > 100);
}
