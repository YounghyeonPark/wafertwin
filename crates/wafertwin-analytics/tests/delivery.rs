//! Delivery KPIs on a hand-made event stream.

use wafertwin_analytics::{compute, delivery, to_json, with_delivery};
use wafertwin_core::{EventKind, SimEvent};

fn lot(t: f64, kind: EventKind, id: &str) -> SimEvent {
    {
        let mut v = SimEvent::new(t, kind);
        v.lot_id = Some(id.into());
        v
    }
}

/// Lots due 100 min after release.
fn due(_: &str, release: f64) -> Option<f64> {
    Some(release + 100.0)
}

fn stream() -> Vec<SimEvent> {
    use EventKind::{LotRelease, LotShip};
    vec![
        lot(0.0, LotRelease, "a"),   // due 100, shipped 90: on time
        lot(10.0, LotRelease, "b"),  // due 110, shipped 170: 60 min late
        lot(20.0, LotRelease, "c"),  // due 120, not shipped by 300: late
        lot(250.0, LotRelease, "d"), // due 350, not shipped, not yet due: left out
        lot(90.0, LotShip, "a"),
        lot(170.0, LotShip, "b"),
        SimEvent::new(300.0, EventKind::ToolState),
    ]
}

#[test]
fn shipped_and_overdue_lots_count_and_lots_not_yet_due_do_not() {
    let d = delivery(&stream(), due);
    assert_eq!((d.lots_due, d.lots_on_time, d.lots_late, d.lots_late_unshipped), (3, 1, 2, 1));
    assert_eq!(d.on_time_share, Some(0.333));
    // tardiness 0, 60, 180 min -> mean 80 min
    assert_eq!(d.mean_tardiness_h, Some(1.33));
    assert_eq!(d.max_lateness_h, Some(3.0));
}

#[test]
fn lots_without_a_due_date_are_left_out_and_early_lots_have_negative_lateness() {
    let d = delivery(&stream(), |lot, r| (lot == "a").then_some(r + 100.0));
    assert_eq!((d.lots_due, d.lots_on_time), (1, 1));
    assert_eq!((d.mean_tardiness_h, d.max_lateness_h), (Some(0.0), Some(-0.17)));
    let none = delivery(&stream(), |_, _| None);
    assert_eq!((none.lots_due, none.on_time_share, none.max_lateness_h), (0, None, None));
}

#[test]
fn kpis_json_has_delivery_only_when_due_dates_are_given() {
    let events = stream();
    assert!(!to_json(&compute(&events, None).unwrap()).contains("delivery"));
    let k = with_delivery(&events, None, due).unwrap();
    assert!(to_json(&k).contains("\"on_time_share\": 0.333"));
    assert_eq!(serde_json::from_str::<wafertwin_analytics::Kpis>(&to_json(&k)).ok(), Some(k));
}

#[test]
fn products_get_their_own_cycle_times_and_delivery() {
    use EventKind::{LotRelease, LotShip};
    let events = vec![
        lot(0.0, LotRelease, "HOT-L00000"),   // shipped after 60 min: on time
        lot(0.0, LotRelease, "BULK-L00000"),  // shipped after 180 min: 80 min late
        lot(30.0, LotRelease, "BULK-L00001"), // not shipped, due 130 < 300: late
        lot(60.0, LotShip, "HOT-L00000"),
        lot(180.0, LotShip, "BULK-L00000"),
        lot(10.0, LotRelease, "x"), // no product: only in the totals
        SimEvent::new(300.0, EventKind::ToolState),
    ];
    let d = delivery(&events, due);
    assert_eq!((d.lots_due, d.lots_on_time), (4, 1));
    let p: Vec<_> = d.products.iter().map(|p| (p.product.as_str(), p.lots_shipped, p.mean_cycle_time_h)).collect();
    assert_eq!(p, [("BULK", 1, Some(3.0)), ("HOT", 1, Some(1.0))]);
    let bulk = &d.products[0];
    assert_eq!((bulk.lots_due, bulk.lots_on_time, bulk.on_time_share), (2, 0, Some(0.0)));
    // tardiness 80 and 170 min
    assert_eq!((bulk.mean_tardiness_h, bulk.max_lateness_h), (Some(2.08), Some(2.83)));
    assert_eq!(d.products[1].on_time_share, Some(1.0));
    // the hand-made stream above has no product ids, so no "products" key
    assert!(!to_json(&with_delivery(&stream(), None, due).unwrap()).contains("products"));
}
