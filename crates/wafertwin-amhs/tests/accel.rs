//! Vehicle acceleration and deceleration: every trip starts and ends at a standstill.

use wafertwin_amhs::travel_time_min;
use wafertwin_core::{AmhsEdge, AmhsGraph, AmhsNode, NodeKind, Validate};

/// port-a -> port-b, 30 m at 2 m/s
fn line(accel: Option<f64>, decel: Option<f64>) -> AmhsGraph {
    let node = |id: &str, x: f64| {
        let mut v = AmhsNode::default();
        v.id = id.into();
        v.x_m = x;
        v.kind = NodeKind::Junction;
        v
    };
    let mut v = AmhsGraph::default();
    v.id = "g".into();
    v.nodes = vec![node("port-a", 0.0), node("port-b", 30.0)];
    v.edges = vec![AmhsEdge::new("port-a", "port-b", 30.0)];
    v.vehicle_speed_m_s = 2.0;
    v.vehicle_accel_m_s2 = accel;
    v.vehicle_decel_m_s2 = decel;
    v
}

#[test]
fn a_long_trip_loses_half_its_ramp_times() {
    // 2 m/s, 1 m/s² up, 2 m/s² down: 2 s + 1 s of ramps over 2 m + 1 m,
    // which take 1.5 s at full speed: 1.5 s more
    let g = line(Some(1.0), Some(2.0));
    assert!((g.ramp_min(30.0) - 1.5 / 60.0).abs() < 1e-15);
    assert!((g.ramp_min(3.0) - 1.5 / 60.0).abs() < 1e-15, "just reaches full speed");
    assert_eq!(travel_time_min(&g, "a", "b", 0.5), 0.5 + 30.0 / 2.0 / 60.0 + g.ramp_min(30.0));
    // the deceleration defaults to the acceleration: 2 s + 2 s over 4 m = 2 s at full speed
    assert!((line(Some(1.0), None).ramp_min(30.0) - 2.0 / 60.0).abs() < 1e-15);
}

#[test]
fn a_short_trip_never_reaches_full_speed() {
    let g = line(Some(1.0), Some(2.0));
    // 1.5 m: peak sqrt(2 x 1.5 x 1 x 2 / 3) = sqrt 2 m/s, up sqrt 2 s, down sqrt 2 / 2 s
    let t = 2f64.sqrt() * 1.5;
    assert!((g.ramp_min(1.5) - (t - 0.75) / 60.0).abs() < 1e-15);
    assert_eq!(g.ramp_min(0.0), 0.0);
    // shorter trips lose less, but more for each metre
    assert!(g.ramp_min(1.5) < g.ramp_min(3.0));
    assert!(g.ramp_min(1.5) / 1.5 > g.ramp_min(3.0) / 3.0);
}

#[test]
fn without_an_acceleration_nothing_changes() {
    let g = line(None, None);
    assert_eq!(g.ramp_min(30.0), 0.0);
    assert_eq!(travel_time_min(&g, "a", "b", 0.5), 0.5 + 30.0 / 2.0 / 60.0);
    let json = serde_json::to_value(&g).unwrap();
    assert!(json.get("vehicle_accel_m_s2").is_none(), "not written when unset");
}

#[test]
fn accelerations_are_positive_and_deceleration_needs_one() {
    assert!(line(Some(1.0), Some(2.0)).validate().is_ok());
    assert!(line(Some(0.0), None).validate().is_err());
    assert!(line(Some(1.0), Some(-1.0)).validate().is_err());
    assert!(line(None, Some(1.0)).validate().is_err());
}
