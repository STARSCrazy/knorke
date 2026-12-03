//! One-dimensional Coulomb friction for driven contact along a slide, used by the elastic
//! demos. Moved here from `knorke-physics` (2026-12-03): the rigid-body solver has its own
//! contact friction; this model only drives the lab's one-axis insertion scenes.

use knorke_math::det;

/// Static and kinetic Coulomb coefficients for one sliding contact pair.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct SlidingFriction {
    static_coefficient: f32,
    kinetic_coefficient: f32,
}

impl SlidingFriction {
    /// Returns `None` unless both coefficients are finite and
    /// `0 <= kinetic_coefficient <= static_coefficient`.
    pub(super) fn new(static_coefficient: f32, kinetic_coefficient: f32) -> Option<Self> {
        (static_coefficient.is_finite()
            && kinetic_coefficient.is_finite()
            && kinetic_coefficient >= 0.0
            && static_coefficient >= kinetic_coefficient)
            .then_some(Self {
                static_coefficient,
                kinetic_coefficient,
            })
    }

    /// Velocity after one step along the slide axis. `drive_delta` is the signed
    /// velocity change from the drive. `normal_delta` is the nonnegative normal
    /// impulse divided by the sliding mass, in the same units as velocity.
    /// At rest, static friction can cancel the drive. In motion, kinetic
    /// friction opposes the resulting motion and can bring it to rest.
    pub(super) fn step(self, velocity: f32, drive_delta: f32, normal_delta: f32) -> f32 {
        let driven = velocity + drive_delta;
        if velocity == 0.0 && driven.abs() <= self.static_coefficient * normal_delta {
            return 0.0;
        }
        let remaining = det::max(driven.abs() - self.kinetic_coefficient * normal_delta, 0.0);
        remaining.copysign(driven)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn static_limit_and_sliding_limit_are_distinct() {
        let dry = SlidingFriction::new(0.8, 0.4).unwrap();
        assert_eq!(dry.step(0.0, 0.75, 1.0), 0.0);
        assert!((dry.step(0.0, 1.0, 1.0) - 0.6).abs() < 1e-6);
        assert!((dry.step(-2.0, 0.0, 1.0) + 1.6).abs() < 1e-6);
        assert_eq!(dry.step(0.2, 0.0, 1.0), 0.0);
        assert_eq!(dry.step(1.0, -1.25, 1.0), 0.0);
        assert_eq!(dry.step(2.0, -0.5, 0.0), 1.5);
        assert!(SlidingFriction::new(0.3, 0.4).is_none());
    }
}
