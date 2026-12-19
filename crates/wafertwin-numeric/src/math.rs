//! Transcendental functions with the same bits on every platform.
//!
//! `f64::ln`, `exp`, `powf`, `sin`, `cos` and `hypot` call the C library, whose
//! results differ in the last bit between platforms (glibc, the MSVC CRT,
//! macOS). These go through the pure-Rust `libm` crate instead (ADR 0005,
//! after stage 8c), so a run gives the same events and sensor values
//! everywhere. `sqrt` needs no wrapper: IEEE 754 requires it correctly rounded.

/// Natural logarithm.
#[inline]
pub fn ln(x: f64) -> f64 {
    libm::log(x)
}

/// `e^x`.
#[inline]
pub fn exp(x: f64) -> f64 {
    libm::exp(x)
}

/// `e^x - 1`, exact for small `x`.
#[inline]
pub fn expm1(x: f64) -> f64 {
    libm::expm1(x)
}

/// The complementary error function, `1 - erf(x)`, exact for large `x`.
#[inline]
pub fn erfc(x: f64) -> f64 {
    libm::erfc(x)
}

/// `x^y` (Python's `x ** y` for floats).
#[inline]
pub fn pow(x: f64, y: f64) -> f64 {
    libm::pow(x, y)
}

/// Sine.
#[inline]
pub fn sin(x: f64) -> f64 {
    libm::sin(x)
}

/// Cosine.
#[inline]
pub fn cos(x: f64) -> f64 {
    libm::cos(x)
}

/// `sqrt(x^2 + y^2)` without overflow (Python's `math.hypot(x, y)`).
#[inline]
pub fn hypot(x: f64, y: f64) -> f64 {
    libm::hypot(x, y)
}
