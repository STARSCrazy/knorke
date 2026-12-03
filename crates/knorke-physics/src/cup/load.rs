//! Mass and inertia of a dynamic cup with the liquid it carries.

use crate::{BodyHandle, BodyKind, D3, Shape3, ShapeOps, Vector, World};
use knorke_math::Vec3;
use knorke_types::{Diagnostic, DiagnosticCode};

/// [`World::set_cup_load`] got a body that is no dynamic cup, or a load out of range.
pub const INVALID_CUP_LOAD: DiagnosticCode = DiagnosticCode::new("knorke.physics.cup.invalid_load");

impl World<D3> {
    /// Updates a dynamic cup's mass and inertia for its carried liquid.
    /// The load is approximated as a level cuboid about the dry centre of mass.
    /// Call at the sync point after transfer and apply any impact impulse separately.
    pub fn set_cup_load(
        &mut self,
        handle: BodyHandle<D3>,
        dry_density: f32,
        liquid_density: f32,
        volume: f32,
    ) -> Result<(), Diagnostic> {
        let body = self.get_mut(handle)?;
        let error = || Diagnostic::error(INVALID_CUP_LOAD, "knorke.physics.cup: invalid cup load");
        let Shape3::Cup(cup) = body.shape else {
            return Err(error());
        };
        if body.kind != BodyKind::Dynamic
            || !dry_density.is_finite()
            || dry_density <= 0.0
            || !liquid_density.is_finite()
            || liquid_density < 0.0
            || !(0.0..=cup.capacity()).contains(&volume)
        {
            return Err(error());
        }
        let (dry_mass, dry_inertia) = body.shape.mass(dry_density);
        let mass = liquid_density * volume;
        let reciprocal = (dry_mass + mass).recip();
        let h = cup.inner_half();
        let half_z = volume / (8.0 * h * h);
        let z = cup.floor_z() + half_z;
        let square = h * h;
        let wet_inertia = Vec3::new(
            square + half_z * half_z,
            square + half_z * half_z,
            2.0 * square,
        ) * (mass / 3.0)
            + Vec3::new(z * z, z * z, 0.0) * mass;
        let inverse_inertia = (dry_inertia + wet_inertia).recip_or_zero();
        if !reciprocal.is_finite() || reciprocal <= 0.0 || !inverse_inertia.is_finite() {
            return Err(error());
        }
        if body.inv_mass != reciprocal
            || (body.inv_inertia != Vec3::ZERO && body.inv_inertia != inverse_inertia)
        {
            body.inv_mass = reciprocal;
            if body.inv_inertia != Vec3::ZERO {
                body.inv_inertia = inverse_inertia;
            }
            body.wake();
        }
        Ok(())
    }
}
