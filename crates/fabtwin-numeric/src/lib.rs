//! Numerics that give the same bits as the Python reference (ADR 0004).
//!
//! Porting module by module is checked by comparing outputs with the Python
//! packages exactly. That only works if random streams, `math.gamma`, `round`
//! and `sum` behave like CPython's, so they live here:
//!
//! - CPython's `random.Random` is [`PyRandom`]: MT19937, same seeding, same
//!   `random`, `gauss`, `normalvariate`, `lognormvariate`, `expovariate`,
//!   `weibullvariate`.
//! - `math.gamma` is [`gamma`]: CPython's own Lanczos code, not libm.
//! - `round(x, ndigits)` for floats is [`py_round`]: correctly rounded, ties to even.
//! - `sum()` of floats is [`py_sum`]: Neumaier compensated, as in Python 3.12+.
//! - `zlib.crc32` is [`crc32`].
//! - `repr(float)` / `str(float)` is [`py_repr`] (CSV and text outputs).
//! - `json.dumps` is [`py_json::to_string`] (field order kept, Python float and ASCII escapes).
//!
//! `log`, `exp`, `pow`, `sin` and `cos` come from the platform's C library in
//! both Python and Rust, so results match only when both use the same one:
//! glibc on Linux, and on Windows the MSVC CRT, i.e. Rust's `*-windows-msvc`
//! toolchain (MinGW's `pow` differs from the CRT's in the last bit).

mod gamma;
pub mod py_json;
mod random;

pub use gamma::gamma;
pub use random::PyRandom;

/// `round(x, ndigits)` for a Python float: the decimal closest to `x`, ties to even.
///
/// Rust's `{:.n}` formatting is exact and rounds ties to even, like CPython's
/// `dtoa`-based float rounding; parsing the result back is exact as well.
pub fn py_round(x: f64, ndigits: u32) -> f64 {
    if !x.is_finite() {
        return x;
    }
    let s = format!("{x:.prec$}", prec = ndigits as usize);
    let r: f64 = s.parse().expect("formatted float parses");
    // Python keeps the sign of zero: round(-0.0001, 2) == -0.0
    if r == 0.0 { 0.0f64.copysign(x) } else { r }
}

/// Python's `sum()` of floats: Neumaier compensated summation (CPython 3.12+).
pub fn py_sum(xs: impl IntoIterator<Item = f64>) -> f64 {
    let mut iter = xs.into_iter();
    // sum() starts from the int 0; 0 + first float is that float exactly.
    let Some(mut total) = iter.next().map(|x| 0.0 + x) else { return 0.0 };
    let mut c = 0.0;
    for x in iter {
        let t = total + x;
        if total.abs() >= x.abs() {
            c += (total - t) + x;
        } else {
            c += (x - t) + total;
        }
        total = t;
    }
    if c != 0.0 && c.is_finite() { total + c } else { total }
}

/// `zlib.crc32(data)`: CRC-32/ISO-HDLC.
pub fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &byte in data {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = if crc & 1 != 0 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
        }
    }
    !crc
}

/// `repr(x)` for a Python float: the shortest digits that round-trip, in
/// fixed notation for decimal exponents -4..=15 (always with a `.`), else
/// scientific with a signed, at least two-digit exponent (`6.2e-05`, `1e+16`).
pub fn py_repr(x: f64) -> String {
    if x.is_nan() {
        return "nan".into();
    }
    if x.is_infinite() {
        return if x > 0.0 { "inf".into() } else { "-inf".into() };
    }
    // Rust's `{:e}` without precision gives the shortest round-trip digits, e.g. "-6.2e-5".
    let e = format!("{x:e}");
    let (mantissa, exp) = e.split_once('e').expect("LowerExp has an exponent");
    let exp: i32 = exp.parse().expect("exponent is an integer");
    let (sign, mantissa) = mantissa.strip_prefix('-').map_or(("", mantissa), |m| ("-", m));
    let digits: String = mantissa.chars().filter(|c| *c != '.').collect();
    if !(-4..16).contains(&exp) {
        let exp_sign = if exp < 0 { '-' } else { '+' };
        return format!("{sign}{mantissa}e{exp_sign}{:02}", exp.abs());
    }
    if exp < 0 {
        return format!("{sign}0.{}{digits}", "0".repeat((-exp - 1) as usize));
    }
    let int_len = exp as usize + 1;
    if digits.len() <= int_len {
        format!("{sign}{digits}{}.0", "0".repeat(int_len - digits.len()))
    } else {
        format!("{sign}{}.{}", &digits[..int_len], &digits[int_len..])
    }
}
