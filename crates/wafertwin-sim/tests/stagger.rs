//! Staggered PM phases (`Scenario::pm_stagger`) on a group of four tools.

use std::collections::BTreeMap;

use serde_json::json;
use wafertwin_core::{
    EquipmentType, EventKind, Layout, ProductSpec, Registry, Route, Scenario, SimEvent, ToolGroup, from_value,
};
use wafertwin_sim::{SimInput, run};

const TOOLS: [&str; 4] = ["T-01", "T-02", "T-03", "T-04"];

/// Lots of 25 wafers every 15 min through one step on group T (4 tools,
/// 30 min a lot: half busy), without failures.
fn simulate(pm: serde_json::Value, stagger: bool) -> Vec<SimEvent> {
    let products: Vec<ProductSpec> = vec![
        from_value(json!({"id": "P", "name": "P", "route_id": "A", "wafer_starts_per_month": 25.0 * 4.0 * 720.0}))
            .unwrap(),
    ];
    let route: Route = from_value(json!({"id": "A", "steps": [
        {"id": "A-1", "name": "process", "tool_group": "T", "process_time_min": 30.0},
    ]}))
    .unwrap();
    let routes = BTreeMap::from([("A".to_string(), route)]);
    let t: EquipmentType = from_value(json!({"id": "T", "name": "T", "footprint_m": [2.0, 3.0], "pm": pm})).unwrap();
    let equipment = BTreeMap::from([("T".to_string(), t)]);
    let groups: Vec<ToolGroup> = vec![from_value(json!({"id": "T", "equipment_type": "T", "count": 4})).unwrap()];
    let layout = {
        let mut v = Layout::default();
        v.id = "l".into();
        v.site_id = "s".into();
        v
    };
    let scenario = {
        let mut v = Scenario::new("stagger");
        v.horizon_h = 24.0 * 5.0;
        v.failures = false;
        v.transport_min = Some(1.0);
        v.pm_stagger = stagger;
        v
    };
    let mut registry = Registry::new();
    wafertwin_sim::dispatch::register(&mut registry);
    let input = SimInput::new(&products, &routes, &groups, &layout, &scenario, &equipment);
    run(input, &registry).unwrap()
}

/// Start times of the PMs of `tool`.
fn pm_starts(events: &[SimEvent], tool: &str) -> Vec<f64> {
    (events.iter())
        .filter(|e| e.kind == EventKind::ToolState && e.tool_id.as_deref() == Some(tool))
        .filter(|e| e.state.as_deref() == Some("PM"))
        .map(|e| e.t)
        .collect()
}

/// The most tools in PM at once.
fn most_in_pm(events: &[SimEvent]) -> usize {
    let mut state: BTreeMap<&str, &str> = BTreeMap::new();
    let mut most = 0;
    for e in events.iter().filter(|e| e.kind == EventKind::ToolState) {
        state.insert(e.tool_id.as_deref().unwrap(), e.state.as_deref().unwrap());
        most = most.max(state.values().filter(|&&s| s == "PM").count());
    }
    most
}

#[test]
fn time_based_pms_start_a_share_of_the_interval_apart() {
    let pm = json!([{"name": "daily", "every_h": 24.0, "duration_h": 4.0}]);
    let together = simulate(pm.clone(), false);
    for tool in TOOLS {
        assert!((1440.0..1470.0).contains(&pm_starts(&together, tool)[0]), "{tool}");
    }
    assert_eq!(most_in_pm(&together), 4);
    let spread = simulate(pm, true);
    // the k-th tool has k/4 of the interval behind it: due at 24, 18, 12, 6 h
    for (k, tool) in TOOLS.iter().enumerate() {
        let starts = pm_starts(&spread, tool);
        let due = (24.0 - 6.0 * k as f64) * 60.0;
        assert!(due <= starts[0] && starts[0] <= due + 30.0, "{tool}: {starts:?}");
        for (a, b) in starts.iter().zip(&starts[1..]) {
            assert!((1440.0 - 30.0..=1440.0 + 30.0).contains(&(b - a)), "{tool}: {starts:?}");
        }
    }
    assert_eq!(most_in_pm(&spread), 1);
}

#[test]
fn counter_based_pms_start_from_a_share_of_the_wafers() {
    let pm = json!([{"name": "wafers", "every_wafers": 1000, "duration_h": 3.0}]);
    let together = simulate(pm.clone(), false);
    let spread = simulate(pm, true);
    assert!(most_in_pm(&together) >= 3, "{}", most_in_pm(&together));
    assert_eq!(most_in_pm(&spread), 1);
    // the tool with most wafers behind it is first; the first PMs come in turn
    let first: Vec<f64> = TOOLS.iter().map(|t| pm_starts(&spread, t)[0]).collect();
    assert!(first.windows(2).all(|w| w[1] < w[0]), "{first:?}");
    // the same PMs over the run: staggering only moves them
    let count = |ev: &[SimEvent]| TOOLS.iter().map(|t| pm_starts(ev, t).len()).sum::<usize>();
    assert!(count(&spread).abs_diff(count(&together)) <= 4, "{} vs {}", count(&spread), count(&together));
}
