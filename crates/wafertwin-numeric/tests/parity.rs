//! Parity with CPython (frozen fixtures, tag `python-reference-final`).
//!
//! Bit for bit where no transcendental function is involved (MT19937,
//! `round`, `sum`, `crc32`, `repr`, `json.dumps`). Values that go through
//! `ln`, `exp`, `pow`, `sin` or `cos` use the pure-Rust `libm` crate since
//! stage 8c (ADR 0005), so they are the same on every platform and within
//! [`LIBM_ULPS`] of CPython on the machine that made the fixtures.

use serde_json::Value;
use wafertwin_numeric::*;

fn fixture() -> Value {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/python.json");
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn f(v: &Value) -> f64 {
    v.as_f64().unwrap()
}

/// Largest distance from CPython, in units in the last place, of a value that
/// goes through libm (measured 2026-12-10: at most 3, in `gauss`).
const LIBM_ULPS: i64 = 4;

fn ulps(got: f64, want: f64) -> i64 {
    (got.to_bits() as i64 - want.to_bits() as i64).abs()
}

/// Within [`LIBM_ULPS`] of CPython.
fn assert_close(what: &str, got: f64, want: f64) {
    let d = ulps(got, want);
    assert!(d <= LIBM_ULPS, "{what}: got {got:?}, python {want:?} ({d} ulp)");
}

/// Exact equality, reported with the difference in units in the last place.
fn assert_bits(what: &str, got: f64, want: f64) {
    if got.to_bits() != want.to_bits() {
        let ulps = (got.to_bits() as i64 - want.to_bits() as i64).abs();
        panic!("{what}: got {got:?}, python {want:?} ({ulps} ulp)");
    }
}

#[test]
fn random_streams_match_cpython() {
    for stream in fixture()["streams"].as_array().unwrap() {
        let seed = stream["seed"].as_u64().unwrap();
        let mut rng = PyRandom::new(seed);
        for (i, want) in stream["random"].as_array().unwrap().iter().enumerate() {
            assert_bits(&format!("seed {seed} random #{i}"), rng.random(), f(want));
        }
        for (i, op) in stream["ops"].as_array().unwrap().iter().enumerate() {
            let (name, args, want) = (op[0].as_str().unwrap(), op[1].as_array().unwrap(), f(&op[2]));
            let a = |k: usize| f(&args[k]);
            let got = match name {
                "random" => rng.random(),
                "gauss" => rng.gauss(a(0), a(1)),
                "normalvariate" => rng.normalvariate(a(0), a(1)),
                "lognormvariate" => rng.lognormvariate(a(0), a(1)),
                "expovariate" => rng.expovariate(a(0)),
                "weibullvariate" => rng.weibullvariate(a(0), a(1)),
                other => panic!("unknown op {other}"),
            };
            let what = format!("seed {seed} op #{i} {name}");
            if name == "random" { assert_bits(&what, got, want) } else { assert_close(&what, got, want) }
        }
    }
}

#[test]
fn gamma_matches_cpython() {
    for case in fixture()["gamma"].as_array().unwrap() {
        let x = f(&case[0]);
        assert_close(&format!("gamma({x})"), gamma(x), f(&case[1]));
    }
}

#[test]
fn round_matches_cpython() {
    for case in fixture()["round"].as_array().unwrap() {
        let (x, n) = (f(&case[0]), case[1].as_u64().unwrap() as u32);
        assert_bits(&format!("round({x:?}, {n})"), py_round(x, n), f(&case[2]));
    }
}

#[test]
fn sum_matches_cpython() {
    for case in fixture()["sum"].as_array().unwrap() {
        let xs: Vec<f64> = case[0].as_array().unwrap().iter().map(f).collect();
        assert_bits(&format!("sum of {} values", xs.len()), py_sum(xs.iter().copied()), f(&case[1]));
    }
}

#[test]
fn crc32_matches_zlib() {
    for case in fixture()["crc32"].as_array().unwrap() {
        let s = case[0].as_str().unwrap();
        assert_eq!(u64::from(crc32(s.as_bytes())), case[1].as_u64().unwrap(), "crc32({s:?})");
    }
}

#[test]
fn repr_matches_cpython() {
    for case in fixture()["repr"].as_array().unwrap() {
        let x = f64::from_bits(case[0].as_u64().unwrap());
        assert_eq!(py_repr(x), case[1].as_str().unwrap(), "repr of bits {:#x}", x.to_bits());
    }
}

#[test]
fn json_dumps_matches_cpython() {
    use wafertwin_numeric::py_json::{Style, to_string};
    for case in fixture()["json"].as_array().unwrap() {
        let v = &case[0];
        for (style, want) in [(Style::Default, &case[1]), (Style::Compact, &case[2]), (Style::Indent(2), &case[3])] {
            assert_eq!(to_string(v, style).unwrap(), want.as_str().unwrap(), "{style:?} of {v}");
        }
    }
}
