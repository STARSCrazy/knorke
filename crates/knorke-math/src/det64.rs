//! Deterministic `f64` functions, the double-precision twin of [`det`](crate::det) (ADR 0011).
//!
//! For models that keep `f64` state, e.g. ports of JavaScript models whose reference results
//! were computed in double precision. Same `libm` routines (a port of musl/fdlibm), same bits
//! on every platform; `f64::exp` and friends are forbidden in the workspace by `clippy.toml`.

macro_rules! unary {
    ($($(#[$doc:meta])* $name:ident => $f64:ident;)+) => {$(
        $(#[$doc])*
        #[inline]
        pub fn $name(x: f64) -> f64 {
            libm::$f64(x)
        }
    )+};
}

unary! {
    /// Sine (radians).
    sin => sin;
    /// Cosine (radians).
    cos => cos;
    /// `e^x`.
    exp => exp;
    /// `e^x - 1`, exact for small `x`.
    exp_m1 => expm1;
    /// Natural logarithm.
    ln => log;
    /// `ln(1 + x)`, exact for small `x`.
    ln_1p => log1p;
    /// Hyperbolic tangent.
    tanh => tanh;
}

/// `x^y`.
#[inline]
pub fn pow(x: f64, y: f64) -> f64 {
    libm::pow(x, y)
}

/// The larger value; `+0.0` beats `-0.0`, a NaN is ignored unless both are NaN
/// (see [`det::max`](crate::det::max) for why `f64::max` is not used).
#[inline]
pub fn max(a: f64, b: f64) -> f64 {
    if a > b || b.is_nan() {
        a
    } else if b > a || a.is_nan() || a.is_sign_negative() {
        b
    } else {
        a
    }
}

/// The smaller value; `-0.0` beats `+0.0`, a NaN is ignored unless both are NaN.
#[inline]
pub fn min(a: f64, b: f64) -> f64 {
    if a < b || b.is_nan() {
        a
    } else if b < a || a.is_nan() || b.is_sign_negative() {
        b
    } else {
        a
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signed_zero_and_nan_are_fixed() {
        assert!(max(-0.0, 0.0).is_sign_positive());
        assert!(max(0.0, -0.0).is_sign_positive());
        assert!(min(-0.0, 0.0).is_sign_negative());
        assert!(min(0.0, -0.0).is_sign_negative());
        assert_eq!(max(f64::NAN, 1.0), 1.0);
        assert_eq!(min(1.0, f64::NAN), 1.0);
    }

    #[test]
    fn exp_m1_is_exact_near_zero() {
        assert_eq!(exp_m1(1e-20), 1e-20);
        assert_eq!(exp(0.0), 1.0);
    }
}
