//! Stateless render samples for grains, droplets, sparks and debris. All input
//! geometry stays in physics coordinates. Never feed these back into collisions.
//! Stable parent seeds prevent flicker when a different parent leaves the view.

use knorke_math::Vec3;
use knorke_types::{Seed, unit_f32};

/// One visible sphere. Carries neither mass nor a simulation handle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sample {
    /// World centre.
    pub position: Vec3,
    /// Visual radius.
    pub radius: f32,
}

/// Divide a carrier into a stratified cluster. The linear subdivision is capped
/// at eight (512 samples), zero hides it and one returns the exact carrier.
/// Samples stay inside the sphere. The stencil can also be instanced on a GPU
/// by passing the origin and a unit radius.
pub fn cluster(
    seed: Seed,
    centre: Vec3,
    radius: f32,
    divisions: u32,
) -> impl ExactSizeIterator<Item = Sample> {
    let n = divisions.min(8);
    let r = radius / n.max(1) as f32;
    (0..n * n * n).map(move |i| {
        if n == 1 {
            return Sample {
                position: centre,
                radius,
            };
        }
        let s = seed.derive(i as u64);
        let axis = |k: u32, j: u64| {
            (2. * k as f32 + 1. - n as f32 + 0.48 * (unit_f32(s.derive(j).0) - 0.5)) * r
        };
        let p = Vec3::new(axis(i % n, 0), axis(i / n % n, 1), axis(i / (n * n), 2));
        let size = r * (0.78 + 0.22 * unit_f32(s.derive(3).0));
        // Map a cube to a ball along rays without accumulating points at the rim.
        let extent = knorke_math::det::max(p.x.abs(), knorke_math::det::max(p.y.abs(), p.z.abs()));
        let span = knorke_math::det::min(extent, radius - size);
        Sample {
            position: centre + p.normalize_or_zero() * span,
            radius: size,
        }
    })
}

/// Render-only ballistic chips from a fracture. Stable for arbitrary seeks.
/// Chips disappear at the ground or at the end of their short lifetime.
pub fn chips(seed: Seed, at: Vec3, age: f32, count: u32) -> impl Iterator<Item = Sample> {
    let count = if (0.0..0.8).contains(&age) { count } else { 0 };
    (0..count).filter_map(move |i| {
        let s = seed.derive(i as u64);
        let u = |j| unit_f32(s.derive(j).0);
        let speed = Vec3::new(6. * u(0) - 3., 8. * u(1) - 3., 4. * u(2));
        let position = at + speed * age - Vec3::new(0., 0., 4.905 * age * age);
        let radius = (0.018 + u(3) * 0.035) * (1. - age / 0.8);
        (position.z >= radius).then_some(Sample { position, radius })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stable_bounded_detail() {
        for n in 0..=9 {
            let points = || cluster(Seed(5), Vec3::ZERO, 2., n);
            assert_eq!(points().len(), n.min(8).pow(3) as usize);
            assert!(points().eq(points()));
            assert!(points().all(|p| p.position.length() + p.radius <= 2.00001));
        }
        assert_eq!(chips(Seed(1), Vec3::ONE, 0.9, 200).count(), 0);
    }
}
