//! Building blocks for continuous state that changes with time: values that ease towards a
//! target, bounded combination of independent inputs, and phases that switch only after
//! the new phase has held for a while.
//!
//! For `f32` and `f64` ([`Real`]); deterministic (ADR 0011), no allocation. The step `dt`
//! is a parameter, so a model may use a fixed tick or variable steps; results only match
//! between runs that use the same steps.

use crate::{det, det64};
use core::ops::{Add, Mul, Neg, Sub};
use knorke_types::{Reader, SnapshotError, SnapshotValue, Writer};

mod sealed {
    pub trait Sealed {}
    impl Sealed for f32 {}
    impl Sealed for f64 {}
}

/// `f32` or `f64`, with the deterministic functions this module needs.
pub trait Real:
    sealed::Sealed
    + Copy
    + PartialOrd
    + Add<Output = Self>
    + Sub<Output = Self>
    + Mul<Output = Self>
    + Neg<Output = Self>
    + core::ops::Div<Output = Self>
{
    /// 0.
    const ZERO: Self;
    /// 1.
    const ONE: Self;
    /// Deterministic `e^x - 1`.
    fn exp_m1(self) -> Self;
    /// Clamped to `0..=1` with deterministic signed zeros.
    fn unit(self) -> Self;
}

impl Real for f32 {
    const ZERO: Self = 0.0;
    const ONE: Self = 1.0;
    fn exp_m1(self) -> Self {
        libm::expm1f(self)
    }
    fn unit(self) -> Self {
        det::max(0.0, det::min(1.0, self))
    }
}

impl Real for f64 {
    const ZERO: Self = 0.0;
    const ONE: Self = 1.0;
    fn exp_m1(self) -> Self {
        det64::exp_m1(self)
    }
    fn unit(self) -> Self {
        det64::max(0.0, det64::min(1.0, self))
    }
}

/// `value` eased towards `target` over `dt` with time constant `tau` (first-order lag).
///
/// Exact for any step size: two steps of `dt/2` land where one step of `dt` does (up to
/// rounding), unlike `value + (target - value) * dt / tau`. After `tau` the gap has shrunk
/// to 1/e.
#[inline]
pub fn approach<T: Real>(value: T, target: T, dt: T, tau: T) -> T {
    value + (target - value) * -(-dt / tau).exp_m1()
}

/// Bounded union of independent inputs in `0..=1`: the strongest input counts fully, the
/// others fill only `amount` of the remaining gap to 1, combined like independent
/// probabilities. Weak inputs nearly add up, strong ones meet a ceiling below 1.
///
/// Sorts `values` in place (descending, after clamping each to `0..=1`) so the result does
/// not depend on input order. Empty → 0.
pub fn noisy_or<T: Real>(values: &mut [T], amount: T) -> T {
    for v in values.iter_mut() {
        *v = v.unit();
    }
    // Unstable sort does not allocate; equal values are interchangeable.
    values.sort_unstable_by(|a, b| b.partial_cmp(a).unwrap_or(core::cmp::Ordering::Equal));
    let Some((&first, rest)) = values.split_first() else {
        return T::ZERO;
    };
    let rest_miss = rest.iter().fold(T::ONE, |p, &v| p * (T::ONE - v));
    (first + amount * (T::ONE - first) * (T::ONE - rest_miss)).unit()
}

/// A phase that changes only after a new candidate has held for a minimum time
/// (hysteresis), so a signal that hovers at a threshold does not flicker between phases.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dwell<P, T> {
    /// The current phase.
    pub phase: P,
    /// Time since `phase` began.
    pub phase_age: T,
    /// The phase last proposed.
    pub candidate: P,
    /// Time `candidate` has been proposed without interruption.
    pub candidate_age: T,
}

impl<P: Copy + PartialEq, T: Real> Dwell<P, T> {
    /// Starts in `phase`.
    pub fn new(phase: P) -> Self {
        Self {
            phase,
            phase_age: T::ZERO,
            candidate: phase,
            candidate_age: T::ZERO,
        }
    }

    /// Advances by `dt` with `candidate` proposed. The phase switches once the candidate
    /// has held for `hold`, or at once when `immediate`. Returns whether it switched.
    pub fn update(&mut self, candidate: P, dt: T, hold: T, immediate: bool) -> bool {
        self.phase_age = self.phase_age + dt;
        if candidate == self.candidate {
            self.candidate_age = self.candidate_age + dt;
        } else {
            self.candidate = candidate;
            self.candidate_age = T::ZERO;
        }
        let switch = candidate != self.phase && (immediate || self.candidate_age >= hold);
        if switch {
            self.phase = candidate;
            self.phase_age = T::ZERO;
        }
        switch
    }
}

impl<P: SnapshotValue, T: SnapshotValue> SnapshotValue for Dwell<P, T> {
    fn put(&self, w: &mut Writer<'_>) {
        self.phase.put(w);
        self.phase_age.put(w);
        self.candidate.put(w);
        self.candidate_age.put(w);
    }
    fn get(r: &mut Reader<'_>) -> Result<Self, SnapshotError> {
        Ok(Self {
            phase: P::get(r)?,
            phase_age: T::get(r)?,
            candidate: P::get(r)?,
            candidate_age: T::get(r)?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn approach_is_step_size_independent() {
        let one = approach(0.0f64, 1.0, 0.2, 1.0);
        let two = approach(approach(0.0f64, 1.0, 0.1, 1.0), 1.0, 0.1, 1.0);
        assert!((one - two).abs() < 1e-15);
        assert!(
            (approach(0.0f32, 1.0, 1.0, 1.0) - (1.0 - 1.0 / core::f32::consts::E)).abs() < 1e-6
        );
    }

    #[test]
    fn noisy_or_is_bounded_and_order_free() {
        assert_eq!(noisy_or::<f64>(&mut [], 0.6), 0.0);
        assert_eq!(noisy_or(&mut [0.3f64], 0.6), 0.3);
        let a = noisy_or(&mut [0.2f64, 0.9, 0.5], 0.6);
        let b = noisy_or(&mut [0.5f64, 0.2, 0.9], 0.6);
        assert_eq!(a.to_bits(), b.to_bits());
        assert!(a > 0.9 && a < 1.0);
        assert_eq!(noisy_or(&mut [2.0f32, 1.0], 0.6), 1.0);
    }

    #[test]
    fn dwell_switches_after_hold_or_immediately() {
        let mut d = Dwell::<u8, f64>::new(0);
        assert!(!d.update(1, 1.0, 2.0, false));
        assert!(!d.update(1, 1.0, 2.0, false));
        assert!(d.update(1, 1.0, 2.0, false));
        assert_eq!((d.phase, d.phase_age), (1, 0.0));
        // A brief other candidate resets the hold time.
        assert!(!d.update(2, 1.0, 2.0, false));
        assert!(!d.update(1, 1.0, 2.0, false));
        assert!(d.update(3, 0.1, 2.0, true));
    }

    #[test]
    fn dwell_round_trips() {
        let mut d = Dwell::<u8, f32>::new(4);
        d.update(5, 0.5, 2.0, false);
        let mut bytes = Vec::new();
        d.put(&mut Writer::new(&mut bytes));
        assert_eq!(Dwell::<u8, f32>::get(&mut Reader::new(&bytes)).unwrap(), d);
    }
}
