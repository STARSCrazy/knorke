//! Water inside moving square vessels.

use super::CupShape;
use crate::liquid::{Parcel, Reservoir, amount, bounded};
use crate::{Body, D3, Shape3};
use knorke_math::{Vec3, det};
use knorke_types::{Reader, SnapshotError, SnapshotValue, Writer};

/// Conserved liquid volume carried by an open rigid cup.
/// A plane under filtered effective gravity approximates surface tilt and
/// determines the unsupported volume. The host routes emitted parcels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CupWater {
    reservoir: Reservoir,
    previous_velocity: Option<Vec3>,
    acceleration: Vec3,
}

impl CupWater {
    /// Creates a cup's water state. Use the same geometry for the rigid body.
    pub fn new(shape: CupShape, volume: f32) -> Option<Self> {
        Some(Self {
            reservoir: Reservoir::new(shape.capacity(), volume)?,
            previous_velocity: None,
            acceleration: Vec3::ZERO,
        })
    }

    /// Remaining volume in cubic world units.
    pub fn volume(self) -> f32 {
        self.reservoir.volume()
    }

    /// Free-surface plane in body coordinates, `normal.dot(position) = offset`.
    /// Clip this plane to the cup interior for drawing.
    pub fn surface_plane(&self, body: &Body<D3>, gravity: Vec3) -> Option<(Vec3, f32)> {
        let Shape3::Cup(cup) = *body.shape() else {
            return None;
        };
        let up = body.rotation().inv_rotate(self.acceleration - gravity);
        Some((up, cup.surface_offset(up, self.volume())?))
    }

    /// Releases the unsupported portion after a pose update, up to a parcel
    /// budget. The returned parcel owns that volume. Translation and rotation
    /// both contribute to the parcel's initial velocity.
    pub fn spill(
        &mut self,
        body: &Body<D3>,
        gravity: Vec3,
        dt: f32,
        parcel_budget: f32,
    ) -> Option<Parcel> {
        let Shape3::Cup(cup) = *body.shape() else {
            return None;
        };
        if !(0.0..=1.0).contains(&dt) || dt == 0.0 || !amount(parcel_budget) || parcel_budget == 0.0
        {
            return None;
        }
        let velocity = body.linear_velocity();
        if let Some(previous) = self.previous_velocity {
            let change = (velocity - previous) * (1.0 / dt);
            let cap = 3.0 * gravity.length();
            let length = change.length();
            let filtered = if length > cap {
                change * (cap / length)
            } else {
                change
            };
            self.acceleration += (filtered - self.acceleration) * (dt * 18.0).clamp(0.0, 1.0);
        }
        self.previous_velocity = Some(velocity);
        let apparent_up = self.acceleration - gravity;
        let rotation = body.rotation();
        let up = rotation.inv_rotate(apparent_up);
        let supported = cup.retained_volume(up);
        let current = self.reservoir.volume;
        let excess = det::max(current - supported, 0.0);
        let remaining = current - det::min(excess, parcel_budget);
        let volume = current - remaining;
        if volume == 0.0 {
            return None;
        }
        let lip = cup.lip(up);
        let radial = Vec3::new(lip.x, lip.y, 0.0);
        let radial_length = radial.length();
        let exit = if radial_length > 0.0 {
            rotation.rotate(radial * (1.0 / radial_length))
        } else {
            Vec3::ZERO
        };
        let shell = cup.outer_half() - cup.inner_half();
        let radius = rotation.rotate(lip + Vec3::new(0.0, 0.0, 0.002)) + exit * (shell * 1.6);
        self.reservoir.volume = remaining;
        Some(Parcel {
            position: body.position() + radius,
            velocity: velocity + body.angular_velocity().cross(radius) + exit * 0.12,
            volume,
        })
    }

    /// Accepts a parcel crossing the moving cup's opening from above to below.
    /// Uses the current cup pose for the segment test. Returns the amount
    /// accepted; the caller retains any overflow.
    pub fn catch(&mut self, body: &Body<D3>, from: Vec3, to: Vec3, volume: f32) -> f32 {
        if !amount(volume) || Self::entry_time(body, from, to).is_none() {
            return 0.0;
        }
        self.reservoir.fill(volume).unwrap_or(0.0)
    }

    /// Segment fraction at which the parcel crosses the open mouth inward.
    pub fn entry_time(body: &Body<D3>, from: Vec3, to: Vec3) -> Option<f32> {
        let Shape3::Cup(cup) = *body.shape() else {
            return None;
        };
        let rotation = body.rotation();
        let a = rotation.inv_rotate(from - body.position());
        let b = rotation.inv_rotate(to - body.position());
        if a.z < cup.rim_z() || b.z >= cup.rim_z() || b.z >= a.z {
            return None;
        }
        let t = (cup.rim_z() - a.z) / (b.z - a.z);
        let crossing = a + (b - a) * t;
        if crossing.x.abs() >= cup.inner_half() || crossing.y.abs() >= cup.inner_half() {
            return None;
        }
        Some(t)
    }
}

impl SnapshotValue for CupWater {
    fn put(&self, writer: &mut Writer<'_>) {
        writer.put(&self.reservoir);
        writer.put(&self.previous_velocity);
        writer.put(&self.acceleration);
    }
    fn get(reader: &mut Reader<'_>) -> Result<Self, SnapshotError> {
        let state = Self {
            reservoir: reader.get()?,
            previous_velocity: reader.get()?,
            acceleration: reader.get()?,
        };
        let valid = |v: Vec3| [v.x, v.y, v.z].into_iter().all(bounded);
        if !state.previous_velocity.is_none_or(valid) || !valid(state.acceleration) {
            return Err(SnapshotError::Invalid(
                "knorke.physics.cup: invalid cup water state",
            ));
        }
        Ok(state)
    }
}
