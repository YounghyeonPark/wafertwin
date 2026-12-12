//! The `bay-rows` solver and the loop through several rows of bays.

use std::collections::BTreeMap;

use serde_json::json;
use wafertwin_amhs::{add_intrabay, add_stocker, build_loop, shortest_path_m};
use wafertwin_core::plugins::{LayoutSolver, SolveContext};
use wafertwin_core::{Layout, SiteSpec, ToolGroup, from_value};
use wafertwin_layout::{BayGridSolver, BayRowsSolver, flow_distance_m};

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

#[test]
fn one_row_without_flows_is_the_bay_grid() {
    let (g, s) = (groups(12), site(200.0));
    let ctx = SolveContext::default();
    assert_eq!(BayRowsSolver { optimize: true }.solve(&g, &s, &ctx), BayGridSolver.solve(&g, &s, &ctx));
}

#[test]
fn bays_go_into_as_many_rows_as_the_width_needs() {
    let (g, s) = (groups(20), site(60.0)); // pitch 9 m: 6 a row, 4 rows of 5
    let l = BayRowsSolver { optimize: false }.solve(&g, &s, &SolveContext::default());
    assert!(l.issues.is_empty(), "{:?}", l.issues);
    let mut ys: Vec<f64> = l.bays.iter().map(|b| b.y_m).collect();
    ys.dedup();
    assert_eq!(ys.len(), 4);
    assert!(!overlaps(&l));
    assert_eq!(l.placements.len(), g.iter().map(|g| g.count as usize).sum::<usize>());
    // every tool in its bay
    for p in &l.placements {
        let b = l.bays.iter().find(|b| b.id == p.bay).unwrap();
        assert!(p.x_m > b.x_m && p.x_m < b.x_m + b.width_m && p.y_m > b.y_m && p.y_m < b.y_m + b.length_m, "{p:?}");
    }
    let narrow =
        BayRowsSolver { optimize: false }.solve(&g, &site(60.0).clone_with_length(30.0), &SolveContext::default());
    assert!(narrow.issues.iter().any(|i| i.contains("rows of bays need")), "{:?}", narrow.issues);
}

trait WithLength {
    fn clone_with_length(&self, m: f64) -> SiteSpec;
}
impl WithLength for SiteSpec {
    fn clone_with_length(&self, m: f64) -> SiteSpec {
        SiteSpec { cleanroom_length_m: m, ..self.clone() }
    }
}

#[test]
fn ordering_by_flow_shortens_the_flow_distance() {
    let (g, s, flows) = (groups(20), site(60.0), chain(20));
    let ctx = SolveContext { flows: &flows, ..SolveContext::default() };
    let plain = BayRowsSolver { optimize: false }.solve(&g, &s, &ctx);
    let opt = BayRowsSolver { optimize: true }.solve(&g, &s, &ctx);
    let (a, b) = (flow_distance_m(&plain, &flows), flow_distance_m(&opt, &flows));
    assert!(b < 0.6 * a, "{a} -> {b} lot-m a month");
    assert!(!overlaps(&opt) && opt.issues.is_empty());
    // the same bays, only in other places
    let ids = |l: &Layout| {
        let mut v: Vec<_> = l.bays.iter().map(|b| (b.id.clone(), b.length_m)).collect();
        v.sort_by(|x, y| x.0.cmp(&y.0));
        v
    };
    assert_eq!(ids(&plain), ids(&opt));
}

#[test]
fn the_loop_through_the_rows_reaches_every_port_and_takes_stockers_and_intrabay_rails() {
    for n in [10, 15, 20] {
        // 2, 3 and 4 rows
        let (g, s) = (groups(n), site(50.0));
        let l = BayRowsSolver { optimize: false }.solve(&g, &s, &SolveContext::default());
        let loop_ = build_loop(&l, 3.0, 4);
        for a in &l.bays {
            for b in &l.bays {
                let m = shortest_path_m(&loop_, &format!("port-{}", a.id), &format!("port-{}", b.id));
                assert!(m.is_finite(), "{} -> {} on {n} bays", a.id, b.id);
            }
        }
        let x = l.bays.iter().map(|b| b.x_m + b.width_m / 2.0).fold(f64::INFINITY, f64::min) - 5.0;
        let with = add_stocker(&loop_, "STOCKER", x).unwrap();
        for b in &l.bays {
            assert!(shortest_path_m(&with, "port-STOCKER", &format!("port-{}", b.id)).is_finite());
            assert!(shortest_path_m(&with, &format!("port-{}", b.id), "port-STOCKER").is_finite());
        }
        let intra = add_intrabay(&with, &l, &g, &BTreeMap::new());
        assert!(intra.issues.is_empty(), "{n} bays: {:?}", intra.issues);
    }
}
