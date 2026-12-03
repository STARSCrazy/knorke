//! What every shape of a space provides, and the contact manifold that collisions fill.

use crate::dim::{Bounds, Dim, Vector};
use core::fmt::Debug;
use knorke_types::SnapshotValue;

/// Most contact points of one manifold (a face on a face in 3D).
pub const MAX_POINTS: usize = 4;

/// One contact point found by a collision test, in world space.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ManifoldPoint<V> {
    /// Midway between the two surfaces.
    pub point: V,
    /// Distance between the surfaces along the normal; negative = penetration.
    pub separation: f32,
    /// Feature key, stable while the same features touch: warm starting matches by it.
    pub id: u32,
}

/// The contact between two shapes: one normal from the first shape to the second, up to
/// [`MAX_POINTS`] points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Manifold<D: Dim> {
    /// Unit normal from shape A to shape B.
    pub normal: D::Vector,
    /// The points; only the first `count` are valid.
    pub points: [ManifoldPoint<D::Vector>; MAX_POINTS],
    /// Number of valid points.
    pub count: usize,
}

impl<D: Dim> Default for Manifold<D> {
    fn default() -> Self {
        Self {
            normal: D::Vector::ZERO,
            points: [ManifoldPoint::default(); MAX_POINTS],
            count: 0,
        }
    }
}

impl<D: Dim> Manifold<D> {
    /// Empties the manifold.
    #[inline]
    pub(crate) fn clear(&mut self) {
        self.count = 0;
    }

    /// Adds a point if there is room.
    #[inline]
    pub(crate) fn push(&mut self, point: D::Vector, separation: f32, id: u32) {
        if self.count < MAX_POINTS {
            self.points[self.count] = ManifoldPoint {
                point,
                separation,
                id,
            };
            self.count += 1;
        }
    }

    /// The valid points.
    #[inline]
    pub fn points(&self) -> &[ManifoldPoint<D::Vector>] {
        &self.points[..self.count]
    }

    /// Swaps the roles of A and B: the normal flips, ids are marked so they do not mix
    /// with the unflipped case.
    #[inline]
    pub(crate) fn flip(&mut self) {
        self.normal = -self.normal;
        for p in &mut self.points[..self.count] {
            p.id ^= 0x8000_0000;
        }
    }

    /// Smallest separation of the valid points (`f32::MAX` if none).
    pub fn min_separation(&self) -> f32 {
        let mut m = f32::MAX;
        for p in self.points() {
            if p.separation < m {
                m = p.separation;
            }
        }
        m
    }
}

/// Everything the world needs from a shape of space `D`.
pub trait ShapeOps<D: Dim>: Clone + Debug + PartialEq + Send + Sync + SnapshotValue {
    /// Number of convex pieces used by casts and overlap queries.
    fn piece_count(&self) -> usize {
        1
    }

    /// A convex piece and its offset in body space. Index must be below `piece_count`.
    fn piece(&self, _index: usize) -> (Self, D::Vector) {
        (self.clone(), D::Vector::ZERO)
    }

    /// Mass and body-frame inertia at `density` (mass per area in 2D, per volume in 3D).
    /// The body origin is the centre of mass.
    fn mass(&self, density: f32) -> (f32, D::Inertia);

    /// World bounds at position `p`, orientation `q`.
    fn bounds(&self, p: D::Vector, q: D::Rotation) -> Bounds<D::Vector>;

    /// Largest distance of the surface from the body origin.
    fn extent(&self) -> f32;

    /// The point of the shape (surface or inside) closest to `x`; `x` itself if inside.
    fn closest_point(&self, p: D::Vector, q: D::Rotation, x: D::Vector) -> D::Vector;

    /// Contact between `a` at `(pa, qa)` and `b` at `(pb, qb)`: points closer than
    /// `margin` (speculative) or penetrating. `out` is overwritten; normal from A to B.
    #[allow(clippy::too_many_arguments)]
    fn collide(
        a: &Self,
        pa: D::Vector,
        qa: D::Rotation,
        b: &Self,
        pb: D::Vector,
        qb: D::Rotation,
        margin: f32,
        out: &mut Manifold<D>,
    );

    /// Structural check for restored or user-built shapes.
    fn validate(&self) -> Result<(), &'static str>;

    /// The point of the core (the shape without its rounding radius) furthest along `dir`,
    /// at position `p`, orientation `q`. Ties go to the first vertex (deterministic).
    fn core_support(&self, p: D::Vector, q: D::Rotation, dir: D::Vector) -> D::Vector;

    /// Rounding radius around the core (circle, sphere, capsule, rounded polygon).
    fn core_radius(&self) -> f32;

    /// Smallest distance of the surface from the body origin (thinnest half-width): a body
    /// moving farther than about this per step can pass through thin walls.
    fn inner_extent(&self) -> f32;
}
