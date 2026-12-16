//! Times to failure at a virtual age (imperfect maintenance).

use serde_json::json;
use wafertwin_core::{EquipmentType, from_value};
use wafertwin_equipment::{PyRandom, sample_residual_ttf_h, sample_ttf_h};

fn eq(dist: &str, shape: f64) -> EquipmentType {
    from_value(json!({"id": "E", "name": "E", "footprint_m": [1.0, 1.0], "mtbf_h": 100.0,
        "failure_dist": dist, "weibull_shape": shape}))
    .unwrap()
}

fn mean_residual(e: &EquipmentType, age: f64) -> f64 {
    let mut rng = PyRandom::new(7);
    (0..20_000).map(|_| sample_residual_ttf_h(e, &mut rng, age).unwrap()).sum::<f64>() / 20_000.0
}

#[test]
fn at_age_zero_it_is_the_plain_draw() {
    let e = eq("weibull", 3.0);
    let (mut a, mut b) = (PyRandom::new(1), PyRandom::new(1));
    for _ in 0..100 {
        assert_eq!(sample_residual_ttf_h(&e, &mut a, 0.0), sample_ttf_h(&e, &mut b));
    }
}

#[test]
fn a_worn_tool_fails_sooner_and_a_random_one_does_not() {
    // Weibull shape 3, mean 100 h: at age 100 h the mean residual life is 29.98 h
    let wear = eq("weibull", 3.0);
    let (new, worn) = (mean_residual(&wear, 0.0), mean_residual(&wear, 100.0));
    assert!((new - 100.0).abs() < 2.0, "{new}");
    assert!((worn - 29.98).abs() < 1.0, "{worn}");
    // exponential failures have no memory
    let random = eq("exponential", 1.0);
    assert!((mean_residual(&random, 100.0) - 100.0).abs() < 3.0);
}
