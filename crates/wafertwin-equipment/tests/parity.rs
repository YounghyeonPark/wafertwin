//! Parity with wafertwin.equipment (frozen fixtures, tag `python-reference-final`).

use serde_json::Value;
use wafertwin_core::{EquipmentType, from_value};
use wafertwin_equipment::*;

fn fixture() -> Value {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/python.json");
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn same_bits(a: f64, b: f64) -> bool {
    a.to_bits() == b.to_bits()
}

/// Draws go through `ln` and `pow` (pure-Rust `libm` since stage 8c, ADR 0005):
/// the same on every platform, and this close to CPython in ulps (measured
/// 2026-12-10: at most 4, in lognormal repair times).
const LIBM_ULPS: i64 = 4;

fn ulps(a: f64, b: f64) -> i64 {
    (a.to_bits() as i64 - b.to_bits() as i64).abs()
}

#[test]
fn reliability_draws_match_python() {
    let fx = fixture();
    let mut checked = 0;
    for case in fx["cases"].as_array().unwrap() {
        let eq: EquipmentType = from_value(case["equipment"].clone()).unwrap();
        let (seed, tool) = (case["seed"].as_u64().unwrap(), case["tool"].as_str().unwrap());
        let draws = case["draws"].as_array().unwrap();
        assert_eq!(can_fail(Some(&eq)), !draws.is_empty(), "{tool}: can_fail");
        let mut rng = tool_rng(seed, tool, "reliability");
        for (i, d) in draws.iter().enumerate() {
            let ttf = sample_ttf_h(&eq, &mut rng).unwrap();
            let ttr = sample_ttr_h(&eq, &mut rng).unwrap();
            let (want_f, want_r) = (d[0].as_f64().unwrap(), d[1].as_f64().unwrap());
            let (df, dr) = (ulps(ttf, want_f), ulps(ttr, want_r));
            assert!(df <= LIBM_ULPS, "{tool} seed {seed} draw {i}: ttf {ttf:?} vs python {want_f:?} ({df} ulp)");
            assert!(dr <= LIBM_ULPS, "{tool} seed {seed} draw {i}: ttr {ttr:?} vs python {want_r:?} ({dr} ulp)");
            checked += 1;
        }
    }
    assert!(checked > 500, "only {checked} draws checked");
}

#[test]
fn availability_matches_python() {
    let fx = fixture();
    let by_id: std::collections::HashMap<String, EquipmentType> = fx["cases"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| {
            let e: EquipmentType = from_value(c["equipment"].clone()).unwrap();
            (e.id.clone(), e)
        })
        .collect();
    for a in fx["availability"].as_array().unwrap() {
        let eq = &by_id[a[0].as_str().unwrap()];
        assert!(same_bits(availability(eq), a[1].as_f64().unwrap()), "{}", eq.id);
        assert_eq!(can_fail(Some(eq)), a[2].as_bool().unwrap(), "{}", eq.id);
    }
    assert!(!can_fail(None));
}

#[test]
fn streams_are_independent_per_tool_and_purpose() {
    let a = tool_rng(0, "ETCH-01", "reliability").random();
    assert_ne!(a, tool_rng(0, "ETCH-02", "reliability").random());
    assert_ne!(a, tool_rng(0, "ETCH-01", "sensor:x").random());
    assert_ne!(a, tool_rng(1, "ETCH-01", "reliability").random());
    assert_eq!(a, tool_rng(0, "ETCH-01", "reliability").random());
}

#[test]
fn catalog_keeps_order_and_replaces_by_id() {
    let mk = |id: &str, h: f64| -> EquipmentType {
        from_value(serde_json::json!({"id": id, "name": id, "footprint_m": [1, 1], "height_m": h})).unwrap()
    };
    let mut c = Catalog::new([mk("B", 1.0), mk("A", 1.0)]);
    c.add(mk("B", 2.0));
    assert_eq!(c.iter().map(|e| e.id.as_str()).collect::<Vec<_>>(), ["B", "A"]);
    assert_eq!(c.get("B").unwrap().height_m, 2.0);
    assert!(c.contains("A") && !c.contains("C"));
    assert_eq!(c.len(), 2);
}
