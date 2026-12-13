//! The `bay-spine` solver and the racetracks along its aisles.

use std::collections::BTreeMap;

use serde_json::json;
use wafertwin_amhs::{add_intrabay, add_stocker, build_loop, shortest_path_m};
use wafertwin_core::plugins::{LayoutSolver, SolveContext};
use wafertwin_core::{Facing, Layout, SiteSpec, ToolGroup, from_value};
use wafertwin_layout::{BayRowsSolver, BaySpineSolver, Rows, SPINE_AISLE_M, flow_distance_m};

fn groups(n: usize) -> Vec<ToolGroup> {
    (0..n)
        .map(|k| from_value(json!({"id": format!("G{k:02}"), "equipment_type": "T", "count": 2 + k % 5})).unwrap())
        .collect()
}

fn site(width: f64) -> SiteSpec {
    from_value(json!({"id": "s", "cleanroom_width_m": width, "cleanroom_length_m": 200.0})).unwrap()
}

/// A chain G00 -> G01 -> ... visited in a scrambled order.
fn chain(n: usize) -> Vec<(String, String, f64)> {
    let order: Vec<usize> = (0..n).map(|k| (k * 7) % n).collect();
    order.windows(2).map(|w| (format!("G{:02}", w[0]), format!("G{:02}", w[1]), 10.0)).collect()
}

fn overlaps(l: &Layout) -> bool {
    l.bays.iter().enumerate().any(|(i, a)| {
        l.bays[i + 1..].iter().any(|b| {
            a.x_m < b.x_m + b.width_m
                && b.x_m < a.x_m + a.width_m
                && a.y_m < b.y_m + b.length_m
                && b.y_m < a.y_m + a.length_m
        })
    })
}

fn all_ports_reach_each_other(l: &Layout, graph: &wafertwin_core::AmhsGraph) {
    for a in &l.bays {
        for b in &l.bays {
            let m = shortest_path_m(graph, &format!("port-{}", a.id), &format!("port-{}", b.id));
            assert!(m.is_finite(), "{} -> {}", a.id, b.id);
        }
    }
}

#[test]
fn rows_pair_up_facing_each_other_across_the_aisle() {
    let (g, s) = (groups(20), site(60.0)); // pitch 9 m: 6 a row, 4 rows of 5, 2 spines
    let l = BaySpineSolver { optimize: false, rows: Rows::Fewest }.solve(&g, &s, &SolveContext::default());
    assert!(l.issues.is_empty(), "{:?}", l.issues);
    assert!(!overlaps(&l));
    let north: Vec<_> = l.bays.iter().filter(|b| b.faces == Facing::North).collect();
    let south: Vec<_> = l.bays.iter().filter(|b| b.faces == Facing::South).collect();
    assert_eq!((north.len(), south.len()), (10, 10));
    // the fronts of a spine face each other across the aisle
    let mut fronts: Vec<f64> = l.bays.iter().map(|b| b.front_y()).collect();
    fronts.sort_by(f64::total_cmp);
    fronts.dedup();
    assert_eq!(fronts.len(), 4);
    assert_eq!(fronts[1] - fronts[0], SPINE_AISLE_M);
    assert_eq!(fronts[3] - fronts[2], SPINE_AISLE_M);
    // every tool in its bay, the first ones at the front
    for p in &l.placements {
        let b = l.bays.iter().find(|b| b.id == p.bay).unwrap();
        assert!(p.x_m > b.x_m && p.x_m < b.x_m + b.width_m && p.y_m > b.y_m && p.y_m < b.y_m + b.length_m, "{p:?}");
        if p.tool_id.ends_with("-01") {
            assert!((p.y_m - b.front_y()).abs() < 3.0, "{p:?} far from the front of {b:?}");
        }
    }
    let short = {
        let mut v = s;
        v.cleanroom_length_m = 50.0;
        v
    };
    let l = BaySpineSolver { optimize: false, rows: Rows::Fewest }.solve(&g, &short, &SolveContext::default());
    assert!(l.issues.iter().any(|i| i.contains("rows of bays need")), "{:?}", l.issues);
}

#[test]
fn the_racetracks_reach_every_port_and_take_stockers_and_intrabay_rails() {
    for n in [5, 10, 15, 20] {
        // 1 to 4 rows: half a spine, a spine, a spine and a half, two spines
        let (g, s) = (groups(n), site(50.0));
        let l = BaySpineSolver { optimize: false, rows: Rows::Fewest }.solve(&g, &s, &SolveContext::default());
        let graph = build_loop(&l, 3.0, 4);
        all_ports_reach_each_other(&l, &graph);
        let x = l.bays.iter().map(|b| b.x_m + b.width_m / 2.0).fold(f64::INFINITY, f64::min) - 5.0;
        let with = add_stocker(&graph, "STOCKER", x).unwrap();
        for b in &l.bays {
            assert!(shortest_path_m(&with, "port-STOCKER", &format!("port-{}", b.id)).is_finite());
            assert!(shortest_path_m(&with, &format!("port-{}", b.id), "port-STOCKER").is_finite());
        }
        assert!(add_stocker(&graph, "FAR", -100.0).is_err());
        let intra = add_intrabay(&with, &l, &g, &BTreeMap::new());
        assert!(intra.issues.is_empty(), "{n} bays: {:?}", intra.issues);
        // every load port reached from its bay's port and back
        for p in &l.placements {
            let (bay, tool) = (format!("port-{}", p.bay), format!("tool-{}", p.tool_id));
            assert!(shortest_path_m(&intra.graph, &bay, &tool).is_finite(), "{tool}");
            assert!(shortest_path_m(&intra.graph, &tool, &bay).is_finite(), "{tool}");
        }
    }
}

#[test]
fn crossovers_keep_moves_across_the_aisle_short() {
    let (g, s) = (groups(10), site(50.0)); // one spine, 5 bays a side
    let l = BaySpineSolver { optimize: false, rows: Rows::Fewest }.solve(&g, &s, &SolveContext::default());
    let graph = build_loop(&l, 3.0, 4);
    let bay = |faces: Facing, k: usize| {
        let mut v: Vec<_> = l.bays.iter().filter(|b| b.faces == faces).collect();
        v.sort_by(|a, b| a.x_m.total_cmp(&b.x_m));
        format!("port-{}", v[k].id)
    };
    // straight across: spur, crossover, spur
    let across = shortest_path_m(&graph, &bay(Facing::North, 2), &bay(Facing::South, 2));
    assert_eq!(across, SPINE_AISLE_M);
    // against a leg's direction: across, along the other leg, back across
    let back = shortest_path_m(&graph, &bay(Facing::North, 3), &bay(Facing::North, 1));
    assert_eq!(back, 2.0 + 2.0 + 2.0 * 9.0 + 2.0 + 2.0);
}

#[test]
fn a_spine_shortens_the_flow_distance_of_the_same_rows() {
    let (g, s, flows) = (groups(20), site(60.0), chain(20));
    let ctx = {
        let mut v = SolveContext::default();
        v.flows = &flows;
        v
    };
    let rows = BayRowsSolver { optimize: true, rows: Rows::Fewest }.solve(&g, &s, &ctx);
    let plain = BaySpineSolver { optimize: false, rows: Rows::Fewest }.solve(&g, &s, &ctx);
    let spine = BaySpineSolver { optimize: true, rows: Rows::Fewest }.solve(&g, &s, &ctx);
    let (r, p, sp) = (flow_distance_m(&rows, &flows), flow_distance_m(&plain, &flows), flow_distance_m(&spine, &flows));
    assert!(sp < p, "{p} -> {sp}");
    assert!(sp < 0.85 * r, "rows {r}, spine {sp} lot-m a month");
    assert!(!overlaps(&spine) && spine.issues.is_empty());
}

#[test]
fn lane_stockers_go_into_every_lane_and_reach_every_bay() {
    use wafertwin_amhs::add_lane_stockers;
    use wafertwin_core::NodeKind;
    let (g, s) = (groups(15), site(50.0));
    let ctx = SolveContext::default();
    // bay-rows: 3 rows, a lane each; bay-spine: 3 rows, a spine (2 lanes) and half a spine (1 lane)
    for (l, lanes) in [
        (BayRowsSolver { optimize: false, rows: Rows::Fewest }.solve(&g, &s, &ctx), 3),
        (BaySpineSolver { optimize: false, rows: Rows::Fewest }.solve(&g, &s, &ctx), 3),
        (BayRowsSolver { optimize: false, rows: Rows::Fewest }.solve(&groups(4), &site(200.0), &ctx), 1),
    ] {
        let x = l.bays.iter().map(|b| b.x_m + b.width_m / 2.0).fold(f64::INFINITY, f64::min) - 5.0;
        let graph = add_stocker(&build_loop(&l, 3.0, 4), "STOCKER", x).unwrap();
        let with = add_lane_stockers(&graph, "BUFFER").unwrap();
        let stockers: Vec<_> =
            with.nodes.iter().filter(|n| n.kind == NodeKind::Stocker && n.id.starts_with("port-BUFFER")).collect();
        assert_eq!(stockers.len(), lanes);
        for st in &stockers {
            for b in &l.bays {
                let p = format!("port-{}", b.id);
                assert!(shortest_path_m(&with, &st.id, &p).is_finite(), "{} -> {p}", st.id);
                assert!(shortest_path_m(&with, &p, &st.id).is_finite(), "{p} -> {}", st.id);
            }
            // in the gap between two bays, not in front of one
            assert!(l.bays.iter().all(|b| st.x_m <= b.x_m || st.x_m >= b.x_m + b.width_m), "{st:?}");
        }
        all_ports_reach_each_other(&l, &with);
        assert!(add_lane_stockers(&with, "BUFFER").is_err(), "names are taken");
        let intra = add_intrabay(&with, &l, &g, &BTreeMap::new());
        assert!(intra.issues.is_empty(), "{:?}", intra.issues);
    }
}
