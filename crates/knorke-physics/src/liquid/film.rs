//! Host-owned surface films attached to moving objects.

use super::{Liquid, LiquidDomain, Material, Parcel, amount, invalid_input};
use knorke_math::{At, Vec3, World3, det};
use knorke_types::{Diagnostic, Reader, SnapshotError, SnapshotValue, Writer};

/// Liquid carried on a patch of a moving body. The host chooses the area,
/// location and material domain at contact. Keep one film per material patch.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BodyFilm {
    area: f32,
    volume: f32,
}

impl BodyFilm {
    /// Creates a dry patch of the given exposed area.
    pub fn new(area: f32) -> Option<Self> {
        (amount(area) && area > 0.0).then_some(Self { area, volume: 0.0 })
    }

    /// Water carried by the patch in cubic world units.
    pub fn volume(self) -> f32 {
        self.volume
    }

    fn room(&self, adhesion: f32) -> f32 {
        det::max(
            det::min(self.area * adhesion, super::LIMIT) - self.volume,
            0.0,
        )
    }

    /// Supplies a thin film directly on this patch at a depth per second.
    /// The material's adhesion caps retained water. Returns the accepted
    /// volume, leaving the excess with the source for optional runoff.
    pub fn seep(
        &mut self,
        material: Material,
        depth_per_second: f32,
        dt: f32,
    ) -> Result<f32, Diagnostic> {
        if !amount(depth_per_second) || !amount(material.adhesion) || !(0.0..=1.0).contains(&dt) {
            return Err(invalid_input(
                "knorke.physics.liquid: invalid film moisture source",
            ));
        }
        let next = self.volume
            + det::min(
                self.room(material.adhesion),
                depth_per_second * self.area * dt,
            );
        let accepted = next - self.volume;
        self.volume = next;
        Ok(accepted)
    }

    /// Factor to apply to a dry contact coefficient at this material patch.
    /// A partial film interpolates between dry and fully wetted friction.
    pub fn friction_ratio(&self, material: Material) -> f32 {
        if !amount(material.adhesion)
            || material.adhesion == 0.0
            || !amount(material.friction_ratio)
        {
            return 1.0;
        }
        let thickness = self.volume / self.area;
        let wetness = (thickness / material.adhesion).clamp(0.0, 1.0);
        1.0 + wetness * (material.friction_ratio - 1.0)
    }

    /// Lifts liquid from the contact voxel up to its material's adhesion
    /// depth times the patch area. A dry contact has no effect.
    pub fn wet_on(
        &mut self,
        liquid: &mut Liquid,
        contact: At<World3, Vec3>,
    ) -> Result<f32, Diagnostic> {
        if !liquid.contains(contact) {
            return Ok(0.0);
        }
        let adhesion = liquid.adhesion_depth();
        let room = self.room(adhesion);
        let accepted = liquid.drain_at(contact, room)?;
        self.volume += accepted;
        Ok(accepted)
    }

    /// Returns part of the film to the world as an ordinary airborne parcel.
    /// A rejected parcel leaves the film unchanged.
    pub fn drip(
        &mut self,
        liquid: &mut impl LiquidDomain,
        at: At<World3, Vec3>,
        velocity: Vec3,
        requested: f32,
    ) -> Result<f32, Diagnostic> {
        if !amount(requested) {
            return Err(invalid_input(
                "knorke.physics.liquid: invalid film drip volume",
            ));
        }
        let next = det::max(self.volume - requested, 0.0);
        let removed = self.volume - next;
        if removed > 0.0 {
            liquid.emit(Parcel {
                position: at.value,
                velocity,
                volume: removed,
            })?;
            self.volume = next;
        }
        Ok(removed)
    }

    /// Optional evaporation. The caller owns the returned vapor volume.
    /// A zero rate keeps the film unchanged.
    pub fn dry(&mut self, depth_per_second: f32, dt: f32) -> Result<f32, Diagnostic> {
        if !amount(depth_per_second) || !(0.0..=1.0).contains(&dt) {
            return Err(invalid_input(
                "knorke.physics.liquid: invalid film drying parameters",
            ));
        }
        let next = det::max(self.volume - depth_per_second * self.area * dt, 0.0);
        let removed = self.volume - next;
        self.volume = next;
        Ok(removed)
    }
}

impl SnapshotValue for BodyFilm {
    fn put(&self, writer: &mut Writer<'_>) {
        writer.put(&self.area);
        writer.put(&self.volume);
    }

    fn get(reader: &mut Reader<'_>) -> Result<Self, SnapshotError> {
        let area = reader.get()?;
        let volume = reader.get()?;
        match Self::new(area) {
            Some(patch) if amount(volume) => Ok(Self { volume, ..patch }),
            _ => Err(SnapshotError::Invalid(
                "knorke.physics.liquid: invalid body film",
            )),
        }
    }
}
