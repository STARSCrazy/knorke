//! Pure helper functions (JS `math.js`). Same expression order as the JS, deterministic
//! `f64` functions from `knorke_math::det64`.

use knorke_math::det64;
use knorke_math::dynamics::{approach, noisy_or};

/// JS `clamp(v)` = `Math.max(0, Math.min(1, v))`.
#[inline]
pub fn clamp(v: f64) -> f64 {
    clamp_to(v, 0.0, 1.0)
}

/// JS `clamp(v, lo, hi)` = `Math.max(lo, Math.min(hi, v))`.
#[inline]
pub fn clamp_to(v: f64, lo: f64, hi: f64) -> f64 {
    det64::max(lo, det64::min(hi, v))
}

/// JS `Math.max`.
#[inline]
pub fn max(a: f64, b: f64) -> f64 {
    det64::max(a, b)
}

/// JS `Math.min`.
#[inline]
pub fn min(a: f64, b: f64) -> f64 {
    det64::min(a, b)
}

/// JS `Math.max(0, ...values)`, folded left to right like JS.
pub fn max0(values: impl IntoIterator<Item = f64>) -> f64 {
    values.into_iter().fold(0.0, det64::max)
}

/// JS `smooth(v, t, dt, tau)` (first-order lag).
#[inline]
pub fn smooth(v: f64, t: f64, dt: f64, tau: f64) -> f64 {
    approach(v, t, dt, tau)
}

/// JS `x ** 2` (V8 computes it with `Math.pow`).
#[inline]
pub fn sq(x: f64) -> f64 {
    det64::pow(x, 2.0)
}

/// JS `bell(x, m, s)` = `exp(-0.5 * ((x - m) / s) ** 2)`.
#[inline]
pub fn bell(x: f64, m: f64, s: f64) -> f64 {
    det64::exp(-0.5 * sq((x - m) / s))
}

/// JS `combine(values, 0.6)`: bounded combination across independent inputs.
pub fn combine(values: &mut [f64]) -> f64 {
    noisy_or(values, 0.6)
}

/// JS `signal(seed, time, channel)`: time-indexed seeded noise in `-1..=1`.
///
/// This is the JS-compatibility noise of the reference model: the hash reproduces
/// `Math.imul` (wrapping `i32` multiply) and `>>>` on `u32` bit for bit, so seeds give the
/// same sequence as in the browser. Not a general-purpose generator; Knorke code would use
/// `knorke_types::splitmix64`.
pub fn signal(seed: f64, time: f64, channel: f64) -> f64 {
    let seed_i = to_int32(seed);
    let hash = |n: f64| -> f64 {
        let a = to_int32(n + channel * 7919.0).wrapping_mul(374761393);
        let b = seed_i.wrapping_mul(668265263);
        let mut x = (a ^ b) as u32;
        x = ((x ^ (x >> 13)) as i32).wrapping_mul(1274126177) as u32;
        (((x ^ (x >> 16)) as f64) / 4294967295.0) * 2.0 - 1.0
    };
    let t = time / 7.0;
    let n = t.floor();
    let u = t - n;
    let f = u * u * (3.0 - 2.0 * u);
    hash(n) * (1.0 - f) + hash(n + 1.0) * f
}

/// ECMAScript `ToInt32` (what `Math.imul` and `| 0` apply to their operands).
fn to_int32(v: f64) -> i32 {
    if !v.is_finite() {
        return 0;
    }
    let t = v.trunc();
    let m = t % 4294967296.0;
    let m = if m < 0.0 { m + 4294967296.0 } else { m };
    (m as u64 as u32) as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn to_int32_wraps_like_js() {
        assert_eq!(to_int32(4294967296.0 + 5.0), 5);
        assert_eq!(to_int32(-1.5), -1);
        assert_eq!(to_int32(2147483648.0), i32::MIN);
    }
}
