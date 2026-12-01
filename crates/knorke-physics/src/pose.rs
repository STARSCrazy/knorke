//! Poses for drawing between two ticks (ADR 0034): the host keeps the pose of the previous
//! tick and blends with `Frame::alpha`. Presentation only; the simulation never reads it.

use crate::body::BodyHandle;
use crate::dim::Dim;
use crate::world::World;

/// Position and orientation of a body.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose<D: Dim> {
    /// Position of the centre of mass.
    pub position: D::Vector,
    /// Orientation.
    pub rotation: D::Rotation,
}

impl<D: Dim> Pose<D> {
    /// `a` at `t = 0`, `b` at `t = 1`: positions linearly, rotations normalised-linearly.
    pub fn lerp(a: &Self, b: &Self, t: f32) -> Self {
        Self {
            position: a.position + (b.position - a.position) * t,
            rotation: D::nlerp(a.rotation, b.rotation, t),
        }
    }
}

impl<D: Dim> World<D> {
    /// The pose of a body.
    pub fn pose(&self, h: BodyHandle<D>) -> Option<Pose<D>> {
        self.body(h).map(|b| Pose {
            position: b.position(),
            rotation: b.rotation(),
        })
    }
}
