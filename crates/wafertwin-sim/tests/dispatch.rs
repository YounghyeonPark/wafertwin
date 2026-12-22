//! The built-in dispatching rules: picks on hand-made queues, and whole runs
//! of the example fab under each rule.

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;

use serde::de::DeserializeOwned;
use serde_json::Value;
use wafertwin_core::plugins::{Dispatcher, QueueEntry};
use wafertwin_core::*;
use wafertwin_sim::dispatch::{BUILT_IN, CriticalRatio, Edd, Fifo, LeastSetup, LeastSetupMostLots, Lifo, Spt};
use wafertwin_sim::{SimInput, run};

fn entry(lot: &str, arrival: f64, due: f64, step: f64, remaining: f64) -> QueueEntry {
    let mut q = QueueEntry::new(lot, arrival);
    q.due_t = due;
    q.step_process_min = step;
    q.remaining_process_min = remaining;
    q
}

#[test]
fn rules_pick_by_their_key_and_break_ties_by_queue_order() {
    let queue = [
        entry("a", 0.0, 900.0, 60.0, 300.0), // CR at 100: 800 / 300 = 2.67
        entry("b", 5.0, 500.0, 30.0, 100.0), // CR 4.0
        entry("c", 9.0, 400.0, 90.0, 200.0), // CR 1.5
        entry("d", 12.0, 400.0, 30.0, 50.0), // CR 6.0
    ];
    let now = 100.0;
    assert_eq!(Fifo.pick(&queue, now), 0);
    assert_eq!(Lifo.pick(&queue, now), 3);
    assert_eq!(Spt.pick(&queue, now), 1, "30 min, b before d");
    assert_eq!(Edd.pick(&queue, now), 2, "due 400, c before d");
    assert_eq!(CriticalRatio.pick(&queue, now), 2);
    assert_eq!(CriticalRatio::ratio(&queue[2], now), 1.5);
    // a late lot (negative ratio) goes first
    let late = [entry("x", 0.0, 900.0, 1.0, 10.0), entry("y", 1.0, 50.0, 1.0, 1000.0)];
    assert_eq!(CriticalRatio.pick(&late, now), 1);
    // one entry, and entries without due dates or process times
    let bare = [QueueEntry::new("p", 0.0), QueueEntry::new("q", 1.0)];
    for (d, want) in [(&Fifo as &dyn Dispatcher, 0), (&Lifo, 1), (&Spt, 0), (&Edd, 0), (&CriticalRatio, 0)] {
        assert_eq!(d.pick(&queue[..1], now), 0);
        assert_eq!(d.pick(&bare, now), want, "all keys equal: queue order");
    }
}

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn read(path: PathBuf) -> Value {
    serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap()
}

fn list<T: DeserializeOwned + Validate>(v: &Value) -> Vec<T> {
    v.as_array().unwrap().iter().map(|x| from_value(x.clone()).unwrap()).collect()
}

/// Share of the lots due within the run that were not shipped by their due
/// time (unshipped lots count, so a rule cannot hide old lots), and the
/// largest lateness among them in minutes.
fn late_share(events: &[SimEvent], due: &HashMap<String, f64>, end: f64) -> (f64, f64) {
    let shipped: HashMap<&str, f64> =
        events.iter().filter(|e| e.kind == EventKind::LotShip).map(|e| (e.lot_id.as_deref().unwrap(), e.t)).collect();
    let (mut n, mut late, mut worst) = (0usize, 0usize, 0f64);
    for (lot, &d) in due.iter().filter(|(_, d)| **d <= end) {
        n += 1;
        let done = shipped.get(lot.as_str()).copied().unwrap_or(end);
        if done > d {
            late += 1;
            worst = worst.max(done - d);
        }
    }
    (late as f64 / n as f64, worst)
}

#[test]
fn every_rule_runs_the_example_and_due_date_rules_cut_the_worst_lateness() {
    let spec = read(root().join("examples/minifab/fabspec.json"));
    let fixture = read(root().join("crates/wafertwin-sim/tests/fixtures/python.json"));
    let products: Vec<ProductSpec> = list::<ProductSpec>(&spec["products"])
        .into_iter()
        .map(|p| {
            let mut v = p;
            v.due_flow_factor = 1.5;
            v
        })
        .collect();
    let routes: BTreeMap<String, Route> =
        list::<Route>(&spec["routes"]).into_iter().map(|r| (r.id.clone(), r)).collect();
    let equipment: BTreeMap<String, EquipmentType> =
        list::<EquipmentType>(&spec["equipment"]).into_iter().map(|e| (e.id.clone(), e)).collect();
    let groups: Vec<ToolGroup> = list(&fixture["groups"]);
    let layout: Layout = from_value(fixture["layout"].clone()).unwrap();
    let amhs: AmhsGraph = from_value(fixture["amhs"].clone()).unwrap();
    // tight due dates (1.5 x raw process time) so that some lots are late
    let scenario = {
        let mut v = Scenario::new("rules");
        v.horizon_h = 24.0 * 10.0;
        v
    };
    let mut registry = Registry::new();
    wafertwin_sim::dispatch::register(&mut registry);

    let allowance = wafertwin_sim::due_allowances(&products, &routes);
    let mut result = BTreeMap::new();
    for rule in BUILT_IN {
        let tgs: Vec<ToolGroup> = groups
            .iter()
            .map(|g| {
                let mut v = g.clone();
                v.dispatch_rule = rule.into();
                v
            })
            .collect();
        let input = {
            let mut v = SimInput::new(&products, &routes, &tgs, &layout, &scenario, &equipment);
            v.amhs = Some(&amhs);
            v
        };
        let events = run(input, &registry).unwrap();
        let due: HashMap<String, f64> = events
            .iter()
            .filter(|e| e.kind == EventKind::LotRelease)
            .map(|e| {
                let lot = e.lot_id.as_deref().unwrap().to_string();
                let product = wafertwin_sim::product_of_lot(&lot).unwrap();
                (lot.clone(), e.t + allowance[product])
            })
            .collect();
        let shipped = events.iter().filter(|e| e.kind == EventKind::LotShip).count();
        assert!(shipped > 100, "{rule}: {shipped} lots shipped");
        result.insert(rule, late_share(&events, &due, scenario.horizon_h * 60.0));
    }
    // Measured 2026-12-10 (share late, worst minutes late): edd and cr (0.088,
    // 389), fifo and spt (0.092, 426), lifo (0.048, 1425). LIFO has the fewest
    // late lots because it lets old lots starve; EDD bounds the worst
    // lateness (Jackson's rule), and CR follows it here.
    println!("{result:?}");
    let worst = |r: &str| result[r].1;
    for rule in ["edd", "cr"] {
        assert!(worst(rule) < worst("fifo") && worst("fifo") < worst("lifo"), "{result:?}");
    }
}

#[test]
fn lot_ids_name_their_product() {
    assert_eq!(wafertwin_sim::product_of_lot("LOGIC-A-L00012"), Some("LOGIC-A"));
    assert_eq!(wafertwin_sim::product_of_lot("X-LONG-L00001"), Some("X-LONG"));
    assert_eq!(wafertwin_sim::product_of_lot("X-LONG"), None);
    assert_eq!(wafertwin_sim::product_of_lot("lot-L"), None);
}

fn setup_entry(lot: &str, arrival: f64, setup: Option<&str>, setup_min: f64) -> QueueEntry {
    let mut q = QueueEntry::new(lot, arrival);
    q.setup = setup.map(str::to_owned);
    q.setup_min = setup_min;
    q
}

#[test]
fn lsm_changes_to_the_setup_state_most_lots_wait_for() {
    let queue = [
        setup_entry("a", 0.0, Some("A"), 20.0),
        setup_entry("b", 1.0, Some("B"), 20.0),
        setup_entry("c", 2.0, Some("B"), 20.0),
        setup_entry("d", 3.0, Some("C"), 20.0),
    ];
    // ls: the first lot needing the least; lsm: the first of B (2 lots)
    assert_eq!(LeastSetup.pick(&queue, 0.0), 0);
    assert_eq!(LeastSetupMostLots.pick(&queue, 0.0), 1);
    // a lot keeping the tool's state goes first, as with ls
    let mut kept = queue.clone();
    kept[3].setup_min = 0.0;
    assert_eq!(LeastSetupMostLots.pick(&kept, 0.0), 3);
    // equal counts: the shorter setup, then queue order
    let mut short = queue.clone();
    short[3] = setup_entry("d", 3.0, Some("A"), 20.0);
    assert_eq!(LeastSetupMostLots.pick(&short, 0.0), 0);
    short[1].setup_min = 10.0;
    short[2].setup_min = 10.0;
    assert_eq!(LeastSetupMostLots.pick(&short, 0.0), 1);
    // no setups: FIFO
    let plain = [setup_entry("x", 0.0, None, 0.0), setup_entry("y", 1.0, None, 0.0)];
    assert_eq!(LeastSetupMostLots.pick(&plain, 0.0), 0);
}
