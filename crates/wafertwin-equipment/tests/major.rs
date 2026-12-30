//! The mean repair time with major failures.

use serde_json::json;
use wafertwin_core::{EquipmentType, from_value};
use wafertwin_equipment::{availability, mean_ttr_h};

fn eq(major: serde_json::Value) -> Result<EquipmentType, String> {
    let e = json!({"id": "A", "name": "A", "footprint_m": [2.0, 3.0], "mtbf_h": 100.0, "mttr_h": 2.0,
                   "failure_dist": "weibull", "weibull_shape": 2.0, "major_failure": major});
    from_value(e).map_err(|e| e.to_string())
}

#[test]
fn major_failures_weigh_into_the_mean_repair_time() {
    let any = eq(json!({"probability": 0.1, "mttr_h": 52.0})).unwrap();
    assert!((mean_ttr_h(&any).unwrap() - 7.0).abs() < 1e-12);
    assert!((availability(&any) - 100.0 / 107.0).abs() < 1e-12);
    // only past 100 h: exp(-(gamma(1.5))^2) = exp(-pi / 4) of the failures come later
    let old = eq(json!({"probability": 0.1, "mttr_h": 52.0, "from_age_h": 100.0})).unwrap();
    let share = (-std::f64::consts::FRAC_PI_4).exp();
    assert!((mean_ttr_h(&old).unwrap() - (2.0 + 5.0 * share)).abs() < 1e-9);
    let none = eq(serde_json::Value::Null).unwrap();
    assert_eq!(mean_ttr_h(&none), Some(2.0));
    let mut twice = any.clone();
    twice.scale_repairs(2.0);
    assert!((mean_ttr_h(&twice).unwrap() - 14.0).abs() < 1e-12);
}

#[test]
fn a_probability_or_time_out_of_range_is_rejected() {
    for bad in [
        json!({"probability": 0.0, "mttr_h": 5.0}),
        json!({"probability": 1.1, "mttr_h": 5.0}),
        json!({"probability": 0.5, "mttr_h": 0.0}),
        json!({"probability": 0.5, "mttr_h": 5.0, "from_age_h": -1.0}),
    ] {
        assert!(eq(bad.clone()).is_err(), "{bad}");
    }
}
