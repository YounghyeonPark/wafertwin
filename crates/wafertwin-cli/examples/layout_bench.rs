//! Layout solvers on a fab spec: flow distance (lot-metres a month on the
//! AMHS loop between the groups' bays), the bays' extent and solve time;
//! then `bay-rows` and `bay-spine` with 1 to 6 rows.
//!
//! `cargo run --release -p wafertwin-cli --example layout_bench -- SPEC [UTILIZATION]`

use std::path::PathBuf;
use std::time::Instant;

use wafertwin_core::Layout;
use wafertwin_core::Registry;
use wafertwin_core::plugins::SolveContext;
use wafertwin_layout::{flow_distance_m, generate_with};

fn main() {
    let mut args = std::env::args().skip(1);
    let spec = PathBuf::from(args.next().expect("usage: layout_bench SPEC [UTILIZATION]"));
    let utilization: f64 = args.next().map_or(0.85, |u| u.parse().expect("a number"));
    let mut registry = Registry::new();
    wafertwin_ingest::register(&mut registry);
    wafertwin_layout::register(&mut registry);
    let fab = wafertwin_ingest::load(&spec, None, &registry).expect("a fab spec");
    let groups = if fab.tool_groups.is_empty() {
        wafertwin_capacity::plan(&fab.products, &fab.routes, &fab.equipment, utilization).expect("a plan")
    } else {
        fab.tool_groups.clone()
    };
    let flows = wafertwin_capacity::group_flows(&fab.products, &fab.routes).expect("flows");
    let ctx = {
        let mut v = SolveContext::default();
        v.equipment = &fab.equipment;
        v.flows = &flows;
        v
    };
    println!("{} groups, {} flows", groups.len(), flows.len());
    let runs = ["bay-grid", "bay-rows", "bay-spine"]
        .map(|s| (s, None))
        .into_iter()
        .chain(["bay-rows", "bay-spine"].into_iter().flat_map(|s| (1..=6).map(move |r| (s, Some(r)))));
    for (solver, rows) in runs {
        let config = rows.map_or(serde_json::Value::Null, |r| serde_json::json!({ "rows": r }));
        let t = Instant::now();
        let layout = generate_with(&groups, &fab.site, solver, &config, &registry, &ctx).expect("a layout");
        let secs = t.elapsed().as_secs_f64();
        let d = flow_distance_m(&layout, &flows);
        let (w, l) = extent(&layout);
        let rows = rows.map_or("auto".to_string(), |r| r.to_string());
        println!(
            "{solver:10} rows {rows:>4}  {:7.2} M lot-m/month  {w:6.1} x {l:5.1} m = {:6.0} m2  {secs:6.3} s  {} issues",
            d / 1e6,
            w * l,
            layout.issues.len()
        );
    }
}

/// Width and length the bays take.
fn extent(l: &Layout) -> (f64, f64) {
    let x0 = l.bays.iter().map(|b| b.x_m).fold(f64::INFINITY, f64::min);
    let x1 = l.bays.iter().map(|b| b.x_m + b.width_m).fold(f64::NEG_INFINITY, f64::max);
    let y0 = l.bays.iter().map(|b| b.y_m).fold(f64::INFINITY, f64::min);
    let y1 = l.bays.iter().map(|b| b.y_m + b.length_m).fold(f64::NEG_INFINITY, f64::max);
    (x1 - x0, y1 - y0)
}
